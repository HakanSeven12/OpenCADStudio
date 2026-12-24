use std::sync::{Arc, Weak};

use glam::{DVec3, Mat4};
use iced::wgpu;

use super::image_gpu;
use crate::scene::live_map::{MapInView, PlacedPicture};
use crate::scene::model::image_model::DecodedImage;

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct Corner {
    clip: [f32; 4],
    uv: [f32; 2],
    behind: [f32; 3],
    opacity: f32,
}

type Uploaded = (Weak<Vec<u8>>, wgpu::Device, wgpu::BindGroup);

thread_local! {
    static UPLOADED: std::cell::RefCell<rustc_hash::FxHashMap<usize, Uploaded>> = Default::default();
}

pub fn release_uploaded() {
    UPLOADED.with_borrow_mut(|uploaded| uploaded.clear());
}

pub struct LiveMapPipeline {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
}

#[derive(Default)]
pub struct LiveMapGpu {
    corners: Option<wgpu::Buffer>,
    triangles: Option<(Triangles, wgpu::Buffer)>,
    pictures: Vec<wgpu::BindGroup>,
}

#[derive(Clone, Copy, PartialEq)]
struct Triangles {
    cells: usize,
    from_the_east: bool,
    from_the_south: bool,
}

impl Triangles {
    fn far_to_near(map: &MapInView, cells: usize) -> Self {
        Self { cells, from_the_east: map.looking[0] > 0.0, from_the_south: map.looking[1] < 0.0 }
    }

    fn corners(self) -> usize {
        (self.cells + 1) * (self.cells + 1)
    }

    fn indices(self) -> Vec<u16> {
        let along = |step: usize, backwards: bool| if backwards { self.cells - 1 - step } else { step };
        (0..self.cells * self.cells)
            .flat_map(|step| {
                let column = along(step % self.cells, self.from_the_east);
                let row = along(step / self.cells, self.from_the_south);
                [(0, 0), (0, 1), (1, 1), (0, 0), (1, 1), (1, 0)]
                    .map(|(right, below)| ((row + below) * (self.cells + 1) + column + right) as u16)
            })
            .collect()
    }
}

impl LiveMapPipeline {
    pub(super) fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        stencil: wgpu::StencilState,
        samples: u32,
    ) -> Self {
        let layout = super::shared_bind_group_layout(
            device,
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("live_map.bgl"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            },
        );
        let pipeline_layout = super::shared_pipeline_layout(
            device,
            &wgpu::PipelineLayoutDescriptor {
                label: Some("live_map.pipeline_layout"),
                bind_group_layouts: &[&layout].map(Some),
                immediate_size: 0,
            },
        );
        let shader = super::shared_shader_module(
            device,
            wgpu::ShaderModuleDescriptor {
                label: Some("live_map.shader"),
                source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../src/shaders/live_map.wgsl"
                )))),
            },
        );
        let pipeline = super::shared_render_pipeline(
            device,
            &wgpu::RenderPipelineDescriptor {
                label: Some("live_map.pipeline"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Corner>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![
                            0 => Float32x4,
                            1 => Float32x2,
                            2 => Float32x3,
                            3 => Float32,
                        ],
                    }],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth24PlusStencil8,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil,
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: samples,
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
            },
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("live_map.sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        Self { pipeline, layout, sampler }
    }

    fn uploaded(&self, device: &wgpu::Device, queue: &wgpu::Queue, picture: &DecodedImage) -> wgpu::BindGroup {
        let key = Arc::as_ptr(&picture.pixels) as usize;
        UPLOADED.with_borrow_mut(|uploaded| {
            if let Some((pixels, owner, group)) = uploaded.get(&key) {
                if pixels.strong_count() > 0 && owner == device {
                    return group.clone();
                }
            }
            uploaded.retain(|_, (pixels, owner, _)| pixels.strong_count() > 0 && owner == device);
            let size = [picture.width, picture.height];
            let texture = image_gpu::mipped_texture(device, queue, &picture.pixels, size, "live_map.picture");
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("live_map.bind_group"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&texture.create_view(&Default::default())),
                    },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                ],
            });
            uploaded.insert(key, (Arc::downgrade(&picture.pixels), device.clone(), group.clone()));
            group
        })
    }
}

fn corners<'a>(placed: &'a PlacedPicture, view_rot: Mat4, eye: DVec3, map: &MapInView) -> impl Iterator<Item = Corner> + 'a {
    let [west, north] = placed.north_west;
    let [east, south] = placed.south_east;
    let cells = placed.heights.cells;
    let (behind, opacity) = (map.behind, map.opacity);
    placed.heights.at_corners.iter().enumerate().map(move |(at, height)| {
        let [across, down] = [at % (cells + 1), at / (cells + 1)].map(|step| step as f64 / cells as f64);
        let place = DVec3::new(west + (east - west) * across, north + (south - north) * down, *height);
        let clip = (view_rot * (place - eye).as_vec3().extend(1.0)).to_array();
        Corner { clip, uv: [across as f32, down as f32], behind, opacity }
    })
}

impl LiveMapGpu {
    pub(super) fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipeline: &LiveMapPipeline,
        map: Option<&MapInView>,
        view_rot: Mat4,
        eye: DVec3,
    ) {
        self.pictures.clear();
        let Some(map) = map.filter(|map| !map.pictures.is_empty()) else {
            self.corners = None;
            return;
        };
        let corners: Vec<Corner> = map.pictures.iter().flat_map(|placed| corners(placed, view_rot, eye, map)).collect();
        let triangles = Triangles::far_to_near(map, map.pictures[0].heights.cells);
        if self.triangles.as_ref().is_none_or(|(there, _)| *there != triangles) {
            let indices = triangles.indices();
            let buffer = super::gpu_upload::upload_buffer(device, queue, "live_map.triangles", &indices, wgpu::BufferUsages::INDEX);
            self.triangles = Some((triangles, buffer));
        }
        let bytes = std::mem::size_of_val(corners.as_slice()) as u64;
        match &self.corners {
            Some(buffer) if buffer.size() >= bytes => queue.write_buffer(buffer, 0, bytemuck::cast_slice(&corners)),
            _ => {
                self.corners = Some(super::gpu_upload::upload_buffer(
                    device,
                    queue,
                    "live_map.corners",
                    &corners,
                    wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                ))
            }
        }
        self.pictures.extend(map.pictures.iter().map(|placed| pipeline.uploaded(device, queue, &placed.picture)));
    }

    pub(super) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, pipeline: &LiveMapPipeline, stencil_reference: u32) {
        let (Some(corners), Some((triangles, indices))) = (&self.corners, &self.triangles) else { return };
        pass.set_pipeline(&pipeline.pipeline);
        pass.set_stencil_reference(stencil_reference);
        pass.set_vertex_buffer(0, corners.slice(..));
        pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint16);
        let indices = 6 * (triangles.cells * triangles.cells) as u32;
        for (at, picture) in self.pictures.iter().enumerate() {
            pass.set_bind_group(0, picture, &[]);
            pass.draw_indexed(0..indices, (at * triangles.corners()) as i32, 0..1);
        }
    }

    pub(super) fn gpu_bytes<'a>(&'a self, counter: &mut super::gpu_memory::ResourceCounter<'a>) -> u64 {
        let triangles = self.triangles.iter().map(|(_, buffer)| buffer);
        self.corners.iter().chain(triangles).map(|buffer| counter.buffer(buffer)).sum()
    }
}
