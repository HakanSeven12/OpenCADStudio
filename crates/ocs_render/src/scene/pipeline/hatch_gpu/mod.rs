//! Capability-selected hatch renderer.
//!
//! `Pipeline` sees one [`HatchGpu`]. This module owns the renderer selection,
//! render pipeline, resident/preview uploads, visibility updates, and draw
//! dispatch. The storage and texture transports remain private implementation
//! details because their bind groups and upload layouts are fundamentally
//! different.

mod storage;
mod texture;

use super::device_capabilities::DeviceCapabilities;
use crate::scene::model::hatch_model::{GradientContours, GradientKind, HatchModel, HatchPattern};
use iced::wgpu;

use storage::StorageHatchBatch;
use texture::TextureHatch;

/// A gradient fill as `gradient.wgsl` draws it: its [`GradientContours`] on
/// the points the fill is drawn at, and the colours at their two ends.
#[derive(Clone, Copy, Debug, Default)]
struct GradientShape {
    mode: u32,
    shape: [f32; 4],
    across: f32,
    colors: [[f32; 4]; 2],
}

impl GradientShape {
    /// The gradient of `hatch`; its first colour for a fill that has none, or
    /// no area for one.
    fn of(hatch: &HatchModel) -> Self {
        let first = Self { mode: 1, colors: [hatch.color; 2], ..Self::default() };
        let HatchPattern::Gradient { angle_deg, color2, kind, invert, shift, .. } = hatch.pattern else {
            return first;
        };
        let Some(frame) = hatch.drawn_gradient_box(angle_deg) else {
            return first;
        };
        let colors = [0.0, 1.0].map(|share| {
            let second = kind.blend(invert, shift, share) as f32;
            std::array::from_fn(|i| hatch.color[i] + (color2[i] - hatch.color[i]) * second)
        });
        // The middle of the frame along and across the angle.
        let [x, y] = frame.center;
        let middle = [x * frame.cos + y * frame.sin, y * frame.cos - x * frame.sin];
        // Points times `per` along the angle, less `from`.
        let along = |per: f64, from: f64| [frame.cos * per, frame.sin * per, (middle[0] + from) * per];
        let (mode, [a, b, c, d], across) = match frame.contours(kind, shift) {
            GradientContours::Lines { start, peak, end } => {
                let [a, b, c] = along(1.0 / (peak - start), start);
                let back = if end > peak { (peak - start) / (end - peak) } else { 0.0 };
                let mode = if kind == GradientKind::Linear { 2 } else { 3 };
                (mode, [a, b, c, back], 0.0)
            }
            GradientContours::Circles { center: [u, w], radius } => {
                let [x, y] = frame.local(u, w);
                (4, [x, y, 1.0 / radius, 0.0], 0.0)
            }
            GradientContours::Parabolas { axis, start, reach, bend } => {
                let [a, b, c] = along((bend / reach).sqrt(), axis);
                (5, [a, b, c, (start + middle[1]) / reach], 1.0 / (bend * reach).sqrt())
            }
        };
        Self { mode, shape: [a, b, c, d].map(|v| v as f32), across: across as f32, colors }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HatchBackendKind {
    Storage,
    Texture,
}

impl HatchBackendKind {
    fn select(capabilities: DeviceCapabilities, force_compatibility: bool) -> Self {
        if !force_compatibility && capabilities.supports_batched_hatch() {
            Self::Storage
        } else {
            Self::Texture
        }
    }
}

enum HatchBackend {
    Storage {
        resident: Vec<StorageHatchBatch>,
        preview: Vec<StorageHatchBatch>,
        /// The selected fills, drawn into the halo mask only.
        selection: Vec<StorageHatchBatch>,
    },
    Texture {
        resident: Vec<TextureHatch>,
        preview: Vec<TextureHatch>,
        selection: Vec<TextureHatch>,
    },
}

/// One hatch renderer whose transport is selected from the active device.
pub struct HatchGpu {
    pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    backend: HatchBackend,
    /// Triangulated fills of the resident set, reused by the next upload.
    fill_meshes: storage::FillMeshCache,
    /// Changes whenever the resident set does ([`Self::resident_generation`]).
    resident_generation: u64,
}

/// A value no resident set has had: a new renderer, or a new upload into an
/// old one, never matches what an earlier one was given.
fn next_resident_generation() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl HatchGpu {
    pub(super) fn gpu_bytes<'a>(&'a self, counter: &mut super::gpu_memory::ResourceCounter<'a>) -> u64 {
        match &self.backend {
            HatchBackend::Storage { resident, preview, selection } => resident
                .iter()
                .chain(preview)
                .chain(selection)
                .map(|batch| {
                    [
                        &batch.vertex_buffer,
                        &batch.index_buffer,
                        &batch.placement_buffer,
                        &batch.instance_buffer,
                        &batch.family_buffer,
                        &batch.dash_buffer,
                        &batch.visibility_buffer,
                    ]
                    .into_iter()
                    .map(|buffer| counter.buffer(buffer))
                    .sum::<u64>()
                })
                .sum(),
            HatchBackend::Texture { resident, preview, selection } => resident
                .iter()
                .chain(preview)
                .chain(selection)
                .map(|batch| batch.gpu_bytes(counter))
                .sum(),
        }
    }

    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        frame_bind_group_layout: &wgpu::BindGroupLayout,
        content_stencil: &wgpu::StencilState,
        capabilities: DeviceCapabilities,
        force_compatibility: bool,
    ) -> Self {
        let backend_kind = HatchBackendKind::select(capabilities, force_compatibility);
        let uses_storage = backend_kind == HatchBackendKind::Storage;
        let bind_group_layout = if uses_storage {
            StorageHatchBatch::bind_group_layout(device)
        } else {
            TextureHatch::bind_group_layout(device)
        };
        let pipeline_layout = crate::scene::pipeline::shared_pipeline_layout(device, &wgpu::PipelineLayoutDescriptor {
            label: Some("hatch.pipeline_layout"),
            bind_group_layouts: &[frame_bind_group_layout, &bind_group_layout].map(Some),
            immediate_size: 0,
        });
        let shader = crate::scene::pipeline::shared_shader_module(device, wgpu::ShaderModuleDescriptor {
            label: Some(if uses_storage {
                "hatch.storage.shader"
            } else {
                "hatch.texture.shader"
            }),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(if uses_storage {
                draw_order_shader!("hatch.wgsl")
            } else {
                draw_order_shader!("hatch_texture.wgsl")
            })),
        });
        let vertex_layouts = if uses_storage {
            vec![
                storage::HatchVertex::layout(),
                storage::HatchPlacement::layout(),
            ]
        } else {
            vec![
                texture::vertex_layout(),
                texture::TextureHatchPlacement::layout(),
            ]
        };
        let pipeline = crate::scene::pipeline::shared_render_pipeline(device, &wgpu::RenderPipelineDescriptor {
            label: Some(if uses_storage {
                "hatch.storage.pipeline"
            } else {
                "hatch.texture.pipeline"
            }),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &vertex_layouts,
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth24PlusStencil8,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: content_stencil.clone(),
                bias: wgpu::DepthBiasState {
                    constant: 1,
                    slope_scale: 1.0,
                    clamp: 0.0,
                },
            }),
            multisample: wgpu::MultisampleState {
                count: super::msaa_samples(),
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        let backend = match backend_kind {
            HatchBackendKind::Storage => HatchBackend::Storage {
                resident: Vec::new(),
                preview: Vec::new(),
                selection: Vec::new(),
            },
            HatchBackendKind::Texture => HatchBackend::Texture {
                resident: Vec::new(),
                preview: Vec::new(),
                selection: Vec::new(),
            },
        };
        Self {
            pipeline,
            bind_group_layout,
            backend,
            fill_meshes: storage::FillMeshCache::default(),
            resident_generation: next_resident_generation(),
        }
    }

    /// Identifies the resident set: visibility masks worked out for one
    /// generation say nothing about another.
    pub fn resident_generation(&self) -> u64 {
        self.resident_generation
    }

    pub fn backend_name(&self) -> &'static str {
        match self.backend {
            HatchBackend::Storage { .. } => "storage",
            HatchBackend::Texture { .. } => "texture",
        }
    }

    pub(super) fn clear(&mut self) {
        self.resident_generation = next_resident_generation();
        self.fill_meshes = storage::FillMeshCache::default();
        match &mut self.backend {
            HatchBackend::Storage { resident, preview, selection } => {
                resident.clear();
                preview.clear();
                selection.clear();
            }
            HatchBackend::Texture { resident, preview, selection } => {
                resident.clear();
                preview.clear();
                selection.clear();
            }
        }
    }

    pub fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, hatches: &[HatchModel]) {
        self.resident_generation = next_resident_generation();
        match &mut self.backend {
            HatchBackend::Storage { resident, .. } => {
                let renderable: Vec<HatchModel> = hatches
                    .iter()
                    .filter(|hatch| hatch.boundary.len() >= 3)
                    .cloned()
                    .collect();
                *resident = StorageHatchBatch::build(
                    device,
                    queue,
                    &self.bind_group_layout,
                    &renderable,
                    &mut self.fill_meshes,
                );
                self.fill_meshes.finish();
            }
            HatchBackend::Texture { resident, .. } => {
                let renderable: Vec<HatchModel> = hatches
                    .iter()
                    .filter(|hatch| hatch.boundary.len() >= 3)
                    .cloned()
                    .collect();
                *resident =
                    TextureHatch::from_models(device, queue, &renderable, &self.bind_group_layout);
            }
        }
    }

    /// Show the resident fills `owner` uploaded (another viewport of the
    /// same drawing). `false` when there is nothing to share this way.
    pub fn share_resident_from(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        owner: &HatchGpu,
    ) -> bool {
        self.resident_generation = next_resident_generation();
        match (&mut self.backend, &owner.backend) {
            (HatchBackend::Storage { resident, .. }, HatchBackend::Storage { resident: theirs, .. }) => {
                *resident = theirs
                    .iter()
                    .map(|batch| batch.share_for_view(device, queue, &self.bind_group_layout))
                    .collect();
                true
            }
            _ => false,
        }
    }

    pub fn upload_preview(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        hatches: &[HatchModel],
    ) {
        self.upload_slot(device, queue, hatches, false);
    }

    /// The selected fills the halo mask draws (see `draw_selection`).
    pub fn upload_selection(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        hatches: &[HatchModel],
    ) {
        self.upload_slot(device, queue, hatches, true);
    }

    pub fn has_selection(&self) -> bool {
        match &self.backend {
            HatchBackend::Storage { selection, .. } => !selection.is_empty(),
            HatchBackend::Texture { selection, .. } => !selection.is_empty(),
        }
    }

    fn upload_slot(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        hatches: &[HatchModel],
        selected: bool,
    ) {
        let renderable: Vec<HatchModel> = hatches
            .iter()
            .filter(|hatch| hatch.boundary.len() >= 3)
            .cloned()
            .collect();
        match &mut self.backend {
            HatchBackend::Storage { preview, selection, .. } => {
                // A throwaway cache: the small preview set must not evict the
                // resident set's triangles.
                let built = StorageHatchBatch::build(
                    device,
                    queue,
                    &self.bind_group_layout,
                    &renderable,
                    &mut storage::FillMeshCache::default(),
                );
                *if selected { selection } else { preview } = built;
            }
            HatchBackend::Texture { preview, selection, .. } => {
                let built =
                    TextureHatch::from_models(device, queue, &renderable, &self.bind_group_layout);
                *if selected { selection } else { preview } = built;
            }
        }
    }

    /// Refresh hatch visibility: for each fill, 0 leaves it out, 1 draws its
    /// triangles and 2 its dot (see `hatch_fill_state`, given its cull box
    /// and its size box). The preview and selected fills too: a dot drawn in
    /// the view is drawn in the selection halo. Texture hatches retain their
    /// existing per-draw behavior and return zero because they have no
    /// visibility buffer.
    pub fn update_visibility(
        &mut self,
        queue: &wgpu::Queue,
        mut state: impl FnMut([f64; 4], [f64; 4]) -> u32,
    ) -> usize {
        let HatchBackend::Storage {
            resident,
            preview,
            selection,
        } = &mut self.backend
        else {
            return 0;
        };
        resident
            .iter_mut()
            .chain(preview.iter_mut())
            .chain(selection.iter_mut())
            .map(|batch| refresh_visibility(batch, queue, &mut state))
            .sum()
    }

    /// [`Self::update_visibility`] for the selected fills (`selected`) or the
    /// preview's only, as they are uploaded.
    pub fn update_slot_visibility(
        &mut self,
        queue: &wgpu::Queue,
        selected: bool,
        mut state: impl FnMut([f64; 4], [f64; 4]) -> u32,
    ) -> usize {
        let HatchBackend::Storage {
            preview, selection, ..
        } = &mut self.backend
        else {
            return 0;
        };
        (if selected { selection } else { preview })
            .iter_mut()
            .map(|batch| refresh_visibility(batch, queue, &mut state))
            .sum()
    }

    /// The states of the selected fills' sources, for tests.
    #[cfg(test)]
    pub(crate) fn selection_states(&self) -> Vec<u32> {
        match &self.backend {
            HatchBackend::Storage { selection, .. } => selection
                .iter()
                .flat_map(|batch| batch.source_visibility[..batch.unique_source_count].to_vec())
                .collect(),
            HatchBackend::Texture { .. } => Vec::new(),
        }
    }

    /// How many draws [`Self::draw`] makes.
    pub fn draw_count(&self) -> usize {
        match &self.backend {
            HatchBackend::Storage { resident, preview, .. } => {
                resident.iter().chain(preview).map(|batch| batch.draws.len()).sum()
            }
            HatchBackend::Texture { resident, preview, .. } => resident.len() + preview.len(),
        }
    }

    pub fn draws_anything(&self) -> bool {
        match &self.backend {
            HatchBackend::Storage { resident, preview, .. } => {
                !resident.is_empty() || !preview.is_empty()
            }
            HatchBackend::Texture { resident, preview, .. } => {
                !resident.is_empty() || !preview.is_empty()
            }
        }
    }

    pub fn draw<'pass>(
        &'pass self,
        pass: &mut wgpu::RenderPass<'pass>,
        frame_bind_group: &'pass wgpu::BindGroup,
        stencil_reference: u32,
    ) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, frame_bind_group, &[]);
        pass.set_stencil_reference(stencil_reference);
        match &self.backend {
            HatchBackend::Storage { resident, preview, .. } => {
                for batch in resident.iter().chain(preview) {
                    pass.set_bind_group(1, &batch.bind_group, &[]);
                    pass.set_vertex_buffer(0, batch.vertex_buffer.slice(..));
                    pass.set_vertex_buffer(1, batch.placement_buffer.slice(..));
                    pass.set_index_buffer(batch.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                    for (indices, instances) in &batch.draws {
                        pass.draw_indexed(indices.clone(), 0, instances.clone());
                    }
                }
            }
            HatchBackend::Texture { resident, preview, .. } => {
                for hatch in resident.iter().chain(preview) {
                    pass.set_bind_group(1, &hatch.bind_group, &[]);
                    pass.set_vertex_buffer(0, hatch.vertex_buffer.slice(..));
                    pass.set_vertex_buffer(1, hatch.placement_buffer.slice(..));
                    pass.set_index_buffer(hatch.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..hatch.index_count, 0, 0..hatch.instance_count);
                }
            }
        }
    }

    /// The selected fills alone, into the halo mask.
    pub fn draw_selection<'pass>(
        &'pass self,
        pass: &mut wgpu::RenderPass<'pass>,
        frame_bind_group: &'pass wgpu::BindGroup,
        stencil_reference: u32,
    ) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, frame_bind_group, &[]);
        pass.set_stencil_reference(stencil_reference);
        match &self.backend {
            HatchBackend::Storage { selection, .. } => {
                for batch in selection {
                    pass.set_bind_group(1, &batch.bind_group, &[]);
                    pass.set_vertex_buffer(0, batch.vertex_buffer.slice(..));
                    pass.set_vertex_buffer(1, batch.placement_buffer.slice(..));
                    pass.set_index_buffer(batch.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                    for (indices, instances) in &batch.draws {
                        pass.draw_indexed(indices.clone(), 0, instances.clone());
                    }
                }
            }
            HatchBackend::Texture { selection, .. } => {
                for hatch in selection {
                    pass.set_bind_group(1, &hatch.bind_group, &[]);
                    pass.set_vertex_buffer(0, hatch.vertex_buffer.slice(..));
                    pass.set_vertex_buffer(1, hatch.placement_buffer.slice(..));
                    pass.set_index_buffer(hatch.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..hatch.index_count, 0, 0..hatch.instance_count);
                }
            }
        }
    }
}

/// Bits of a hatch vertex's instance index that tag the corners of its
/// fill's lead triangle ([`dot_ready_mesh`]); the rest is the index.
pub(super) const DOT_CORNER_SHIFT: u32 = 30;

/// Puts first a triangle with an edge no other triangle of the mesh shares,
/// turned so that this edge joins its second and third corners. A fill drawn
/// as a dot moves those two corners apart and every other vertex to one point
/// ([`dot_corner`]): only that triangle keeps an area, so the dot is drawn
/// once, even by a see-through fill. A mesh without such an edge (only
/// repeated triangles) is left as it is.
pub(super) fn dot_ready_mesh(indices: &mut [u32]) {
    let triangles = indices.len() / 3;
    if triangles == 0 {
        return;
    }
    let corners = |indices: &[u32], t: usize| [indices[3 * t], indices[3 * t + 1], indices[3 * t + 2]];
    let edge = |a: u32, b: u32| if a < b { (a, b) } else { (b, a) };
    let mut uses: rustc_hash::FxHashMap<(u32, u32), u32> = rustc_hash::FxHashMap::default();
    for t in 0..triangles {
        let [a, b, c] = corners(indices, t);
        for (p, q) in [(a, b), (b, c), (c, a)] {
            *uses.entry(edge(p, q)).or_insert(0) += 1;
        }
    }
    for t in 0..triangles {
        let [a, b, c] = corners(indices, t);
        if a == b || b == c || c == a {
            continue;
        }
        for [p, q, r] in [[a, b, c], [b, c, a], [c, a, b]] {
            if uses[&edge(p, q)] == 1 {
                // (r, p, q) turns the triangle without changing its winding.
                indices.copy_within(0..3, 3 * t);
                indices[0..3].copy_from_slice(&[r, p, q]);
                return;
            }
        }
    }
}

/// The corner tag of a fill's vertex `local` (an index into its mesh's
/// vertices): 1 and 2 for the ends of the lead triangle's outline edge, 0 for
/// every other vertex.
pub(super) fn dot_corner(local: u32, indices: &[u32]) -> u32 {
    match indices {
        [_, first, _, ..] if local == *first => 1,
        [_, _, second, ..] if local == *second => 2,
        _ => 0,
    }
}

/// Work out `batch`'s fill states with `state` and upload them: 0 leaves a
/// fill out, 1 draws its triangles, 2 its dot. The first placement of a
/// batch with sources of its own draws by its source's state.
fn refresh_visibility(
    batch: &mut StorageHatchBatch,
    queue: &wgpu::Queue,
    state: &mut impl FnMut([f64; 4], [f64; 4]) -> u32,
) -> usize {
    for index in 0..batch.unique_source_count {
        batch.source_visibility[index] = state(batch.source_aabbs[index], batch.source_sizes[index]);
    }
    for index in batch.unique_source_count..batch.source_visibility.len() {
        batch.source_visibility[index] = 1;
    }
    for (index, aabb) in batch.instance_aabbs.iter().copied().enumerate() {
        batch.placements[index].visible = if index == 0 && batch.unique_source_count > 0 {
            1
        } else {
            state(aabb, batch.instance_sizes[index])
        };
    }
    batch.upload_visibility(queue);
    batch.instance_aabbs.len() + batch.unique_source_count
}

#[cfg(test)]
mod gradient_shape_tests {
    use super::*;

    /// `gradient_blend` of `gradient.wgsl`.
    fn gradient_blend(gradient: &GradientShape, [x, y]: [f64; 2]) -> f64 {
        let [a, b, c, d] = gradient.shape.map(f64::from);
        let along = x * a + y * b - c;
        let share = match gradient.mode {
            4 => 1.0 - (x - a).hypot(y - b) * c,
            5 => d - (y * a - x * b) * f64::from(gradient.across) - along * along,
            _ => along.min(1.0 - (along - 1.0) * d),
        };
        let share = share.clamp(0.0, 1.0);
        if gradient.mode == 2 { share } else { (std::f64::consts::FRAC_PI_2 * share).sin() }
    }

    /// The packed shapes give the colours of a plot; the shader itself is
    /// measured in `hatch_gradient_tests`, which needs a GPU.
    #[test]
    fn the_packed_shapes_are_those_of_a_plot() {
        let base = crate::scene::pipeline::hatch_tone_tests::lines_hatch(3.0);
        for (kind, invert) in GradientKind::CHOICES {
            for (angle_deg, shift) in [(0.0, 0.0), (90.0, 0.0), (30.0, 0.4), (215.0, 1.0)] {
                let hatch = HatchModel {
                    boundary: vec![[10.0, 5.0], [90.0, 5.0], [80.0, 45.0], [10.0, 35.0]].into(),
                    pattern: HatchPattern::Gradient {
                        angle_deg,
                        color2: [1.0; 4],
                        kind,
                        invert,
                        shift,
                        frame: None,
                    },
                    color: [0.0, 0.0, 0.0, 1.0],
                    ..base.clone()
                };
                let packed = GradientShape::of(&hatch);
                let [from, to] = packed.colors.map(|color| f64::from(color[0]));
                let frame = hatch.gradient_box(angle_deg).unwrap();
                for at in [[10.0, 5.0], [50.0, 25.0], [85.0, 10.0], [20.0, 35.0], [79.0, 44.0]] {
                    let [u, w] = frame.along(at);
                    let plotted = frame.mix(kind, invert, shift, u, w);
                    let shown = from + (to - from) * gradient_blend(&packed, at);
                    assert!(
                        (shown - plotted).abs() < 1e-4,
                        "{kind:?} {invert} {angle_deg}° shift {shift} at {at:?}: {shown}, not {plotted}"
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{DeviceCapabilities, HatchBackendKind};

    fn capabilities(storage_bindings: u32) -> DeviceCapabilities {
        DeviceCapabilities {
            max_storage_buffers_per_shader_stage: storage_bindings,
            max_inter_stage_shader_components: 31,
            max_vertex_attributes: 16,
        }
    }

    #[test]
    fn selects_backend_from_device_limits() {
        assert_eq!(
            HatchBackendKind::select(capabilities(4), false),
            HatchBackendKind::Storage
        );
        assert_eq!(
            HatchBackendKind::select(capabilities(3), false),
            HatchBackendKind::Texture
        );
    }

    #[test]
    fn compatibility_override_selects_texture_backend() {
        assert_eq!(
            HatchBackendKind::select(capabilities(8), true),
            HatchBackendKind::Texture
        );
    }

    /// The triangles a dot draws: corner 0 at (-1, -1), 1 at (3, -1) and
    /// 2 at (-1, 3), as the hatch vertex shader places them. Returns how
    /// many keep an area.
    fn dot_triangles(indices: &[u32]) -> usize {
        let place = |local: u32| match super::dot_corner(local, indices) {
            1 => [3.0f32, -1.0],
            2 => [-1.0, 3.0],
            _ => [-1.0, -1.0],
        };
        indices
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|t| {
                let [a, b, c] = [place(t[0]), place(t[1]), place(t[2])];
                ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() > 1e-6
            })
            .count()
    }

    fn mesh_of(outline: &[[f32; 2]]) -> Vec<u32> {
        let hatch = crate::scene::model::hatch_model::HatchModel {
            boundary: std::sync::Arc::new(outline.to_vec()),
            ..crate::scene::pipeline::hatch_tone_tests::lines_hatch(1.0)
        };
        hatch.drawn_mesh().1
    }

    #[test]
    fn a_dot_draws_one_triangle_of_its_fill() {
        let square = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let polygon: Vec<[f32; 2]> = (0..64)
            .map(|k| {
                let a = k as f32 / 64.0 * std::f32::consts::TAU;
                [a.cos(), a.sin()]
            })
            .collect();
        let mut ring = polygon.clone();
        ring.push([f32::NAN, f32::NAN]);
        ring.extend(polygon.iter().rev().map(|[x, y]| [x * 0.5, y * 0.5]));
        let ell = vec![
            [0.0, 0.0],
            [2.0, 0.0],
            [2.0, 1.0],
            [1.0, 1.0],
            [1.0, 2.0],
            [0.0, 2.0],
        ];
        for outline in [square, polygon, ring, ell] {
            let mut indices = mesh_of(&outline);
            assert!(indices.len() >= 3);
            let mut before: Vec<[u32; 3]> = indices
                .as_chunks::<3>()
                .0
                .iter()
                .map(|&(mut t)| {
                    t.sort();
                    t
                })
                .collect();
            super::dot_ready_mesh(&mut indices);
            let mut after: Vec<[u32; 3]> = indices
                .as_chunks::<3>()
                .0
                .iter()
                .map(|&(mut t)| {
                    t.sort();
                    t
                })
                .collect();
            before.sort();
            after.sort();
            assert_eq!(before, after, "the same triangles");
            assert_eq!(dot_triangles(&indices), 1, "one triangle keeps an area");
        }
    }

    #[test]
    fn a_dot_leads_with_a_triangle_on_the_outline() {
        // A fan around an inner vertex 0: the first triangle shares both its
        // edges at 0 with its neighbours, only its outer edge is on the
        // outline. Turned, that edge joins the second and third corners.
        let mut indices = vec![0, 1, 2, 0, 2, 3, 0, 3, 4, 0, 4, 1];
        super::dot_ready_mesh(&mut indices);
        assert_eq!(&indices[0..3], &[0, 1, 2]);
        assert_eq!(dot_triangles(&indices), 1);
        // A triangle cut in four: the middle one comes first and shares
        // every edge (midpoints 3, 4 and 5 of the sides 0-1, 1-2 and 2-0).
        let mut inner = vec![3, 4, 5, 0, 3, 5, 3, 1, 4, 5, 4, 2];
        super::dot_ready_mesh(&mut inner);
        assert_eq!(&inner[0..3], &[5, 0, 3], "a corner triangle leads");
        assert_eq!(dot_triangles(&inner), 1);
    }
}
