// The pipelines that bring the finished picture to the surface: the blit and
// the selection halo.

use super::*;

/// The layouts of the blit and of the halo composite.
pub(super) fn blit_layouts(
    device: &wgpu::Device,
) -> (wgpu::BindGroupLayout, wgpu::BindGroupLayout) {
    let blit_entries = [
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
        wgpu::BindGroupLayoutEntry {
            binding: 2,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        },
    ];
    let blit_bgl = crate::scene::pipeline::shared_bind_group_layout(device, &wgpu::BindGroupLayoutDescriptor {
        label: Some("blit.bgl"),
        entries: &blit_entries,
    });
    // The halo composite also reads the full-size mask.
    let glow_bgl = crate::scene::pipeline::shared_bind_group_layout(device, &wgpu::BindGroupLayoutDescriptor {
        label: Some("glow.bgl"),
        entries: &[
            blit_entries[0],
            blit_entries[1],
            blit_entries[2],
            wgpu::BindGroupLayoutEntry { binding: 3, ..blit_entries[0] },
            wgpu::BindGroupLayoutEntry { binding: 4, ..blit_entries[0] },
        ],
    });
    (blit_bgl, glow_bgl)
}

pub(super) struct BlitPipelines {
    /// Pipeline + resources for blitting the resolve texture to the surface target.
    pub(super) blit_pipeline: wgpu::RenderPipeline,
    /// Composites the highlight overlay as a halo around the objects.
    pub(super) glow_pipeline: wgpu::RenderPipeline,
    pub(super) halo_tiles_pipeline: wgpu::RenderPipeline,
    pub(super) halo_rows_pipeline: wgpu::RenderPipeline,
    pub(super) halo_bake_pipeline: wgpu::RenderPipeline,
}

impl BlitPipelines {
    pub(super) fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        blit_bgl: &wgpu::BindGroupLayout,
        glow_bgl: &wgpu::BindGroupLayout,
    ) -> Self {
        let blit_shader = crate::scene::pipeline::shared_shader_module(device, wgpu::ShaderModuleDescriptor {
            label: Some("blit.shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
                "../../../../../src/shaders/blit.wgsl"
            ))),
        });
        let blit_layout = crate::scene::pipeline::shared_pipeline_layout(device, &wgpu::PipelineLayoutDescriptor {
            label: Some("blit.pipeline_layout"),
            bind_group_layouts: &[blit_bgl].map(Some),
            immediate_size: 0,
        });
        let glow_layout = crate::scene::pipeline::shared_pipeline_layout(device, &wgpu::PipelineLayoutDescriptor {
            label: Some("glow.pipeline_layout"),
            bind_group_layouts: &[glow_bgl].map(Some),
            immediate_size: 0,
        });
        let make_pipeline = |label: &'static str,
                             entry: &'static str,
                             layout: &wgpu::PipelineLayout,
                             target: &wgpu::ColorTargetState| {
            crate::scene::pipeline::shared_render_pipeline(device, &wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: &blit_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &blit_shader,
                    entry_point: Some(entry),
                    targets: &[Some(target.clone())],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let surface = wgpu::ColorTargetState {
            format,
            // Premultiplied-alpha blend: the geometry passes already
            // wrote into a transparent MSAA target with standard
            // `SrcAlpha / 1-SrcAlpha` blending, so AA-edge fragments
            // sit as `(rgb * a, a)` in the resolve texture. Treating
            // that as straight alpha during the surface blit would
            // multiply by alpha a second time and darken thin lines
            // / curves. `PREMULTIPLIED_ALPHA_BLENDING` uses `One` as
            // the source colour factor and leaves the dst weighted
            // by `1-SrcAlpha`, which is the correct compositing
            // operator for already-premultiplied content.
            blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            write_mask: wgpu::ColorWrites::ALL,
        };
        // The halo is found at full size, and only when the mask changes.
        let halo = wgpu::ColorTargetState {
            format: super::HALO_FORMAT,
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        };
        Self {
            blit_pipeline: make_pipeline("blit.pipeline", "fs_main", &blit_layout, &surface),
            // The hover / selection halo, composited from the highlight overlay.
            glow_pipeline: make_pipeline("glow.pipeline", "fs_glow", &glow_layout, &surface),
            halo_tiles_pipeline: make_pipeline(
                "halo_tiles.pipeline",
                "fs_halo_tiles",
                &blit_layout,
                &halo,
            ),
            halo_rows_pipeline: make_pipeline(
                "halo_rows.pipeline",
                "fs_halo_rows",
                &glow_layout,
                &halo,
            ),
            halo_bake_pipeline: make_pipeline(
                "halo_bake.pipeline",
                "fs_halo_bake",
                &glow_layout,
                &halo,
            ),
        }
    }
}
