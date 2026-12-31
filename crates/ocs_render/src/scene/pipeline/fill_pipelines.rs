// The pipelines that draw areas and sprites: the background, clip masks,
// wipeouts, images and point clouds.

use super::builder::PipelineSetup;
use super::*;

pub(super) fn background_pipeline(setup: &PipelineSetup<'_>) -> wgpu::RenderPipeline {
    let PipelineSetup { device, format, frame_bgl, content_stencil } = *setup;
    let background_shader = crate::scene::pipeline::shared_shader_module(device, wgpu::ShaderModuleDescriptor {
        label: Some("background.shader"),
        source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
            "../../../../../src/shaders/background.wgsl"
        ))),
    });
    let background_layout = crate::scene::pipeline::shared_pipeline_layout(device, &wgpu::PipelineLayoutDescriptor {
        label: Some("background.pipeline_layout"),
        bind_group_layouts: &[Some(frame_bgl)],
        immediate_size: 0,
    });
    crate::scene::pipeline::shared_render_pipeline(device, &wgpu::RenderPipelineDescriptor {
        label: Some("background.pipeline"),
        layout: Some(&background_layout),
        vertex: wgpu::VertexState {
            module: &background_shader,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth24PlusStencil8,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: content_stencil.clone(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: msaa_samples(),
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        fragment: Some(wgpu::FragmentState {
            module: &background_shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::REPLACE),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// Stamps a viewport / XCLIP boundary polygon into the stencil buffer:
/// no colour, no depth, stencil `Invert` (even-odd fill → interior marked
/// for any polygon, convex or not). The boundary is drawn as a triangle
/// fan in paper coordinates and transformed exactly like wires.
pub(super) fn clip_mask_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let clip_mask_shader = crate::scene::pipeline::shared_shader_module(device, wgpu::ShaderModuleDescriptor {
        label: Some("clip_mask.shader"),
        source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
            "../../../../../src/shaders/clip_mask.wgsl"
        ))),
    });
    let clip_mask_layout = crate::scene::pipeline::shared_pipeline_layout(device, &wgpu::PipelineLayoutDescriptor {
        label: Some("clip_mask.pipeline_layout"),
        bind_group_layouts: &[],
        immediate_size: 0,
    });
    crate::scene::pipeline::shared_render_pipeline(device, &wgpu::RenderPipelineDescriptor {
        label: Some("clip_mask.pipeline"),
        layout: Some(&clip_mask_layout),
        vertex: wgpu::VertexState {
            module: &clip_mask_shader,
            entry_point: Some("vs_main"),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: 8,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &[wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x2,
                }],
            }],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth24PlusStencil8,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: wgpu::StencilState {
                front: wgpu::StencilFaceState {
                    compare: wgpu::CompareFunction::Always,
                    fail_op: wgpu::StencilOperation::Keep,
                    depth_fail_op: wgpu::StencilOperation::Keep,
                    pass_op: wgpu::StencilOperation::Invert,
                },
                back: wgpu::StencilFaceState {
                    compare: wgpu::CompareFunction::Always,
                    fail_op: wgpu::StencilOperation::Keep,
                    depth_fail_op: wgpu::StencilOperation::Keep,
                    pass_op: wgpu::StencilOperation::Invert,
                },
                read_mask: 0xff,
                write_mask: 0xff,
            },
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: msaa_samples(),
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        fragment: Some(wgpu::FragmentState {
            module: &clip_mask_shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::empty(),
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// The layout of a wipeout's own data, and the pipeline.
pub(super) fn wipeout_pipeline(
    setup: &PipelineSetup<'_>,
) -> (wgpu::BindGroupLayout, wgpu::RenderPipeline) {
    let PipelineSetup { device, format, frame_bgl, content_stencil } = *setup;
    // Binding 0 carries the fill plane; boundary and family data are
    // fragment-only.
    let hatch_entry = |binding: u32, vis: wgpu::ShaderStages| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: vis,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: binding < 2,
            min_binding_size: None,
        },
        count: None,
    };
    let frag = wgpu::ShaderStages::FRAGMENT;
    let vert_frag = wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT;
    let wipeout_bgl1 = crate::scene::pipeline::shared_bind_group_layout(device, &wgpu::BindGroupLayoutDescriptor {
        label: Some("wipeout.bgl1"),
        entries: &[
            hatch_entry(0, vert_frag),
            hatch_entry(1, frag),
            hatch_entry(2, frag),
        ],
    });

    let wipeout_layout = crate::scene::pipeline::shared_pipeline_layout(device, &wgpu::PipelineLayoutDescriptor {
        label: Some("wipeout.pipeline_layout"),
        bind_group_layouts: &[frame_bgl, &wipeout_bgl1].map(Some),
        immediate_size: 0,
    });

    let wipeout_shader = crate::scene::pipeline::shared_shader_module(device, wgpu::ShaderModuleDescriptor {
        label: Some("wipeout.shader"),
        source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(draw_order_shader!(
            "wipeout.wgsl"
        ))),
    });

    let wipeout_pipeline = crate::scene::pipeline::shared_render_pipeline(device, &wgpu::RenderPipelineDescriptor {
        label: Some("wipeout.pipeline"),
        layout: Some(&wipeout_layout),
        vertex: wgpu::VertexState {
            module: &wipeout_shader,
            entry_point: Some("vs_main"),
            buffers: &[
                wipeout_gpu::HatchVertex::layout(),
                wipeout_gpu::WipeoutPlacement::layout(),
            ],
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
            // The shader already applies draw order. A raster bias can
            // jump across a block's narrow range and erase its foreground
            // — block text clears its siblings' wipes by only 9-16 depth
            // quanta, so the pipeline must stay bias-free. Coincident ties
            // still resolve toward the mask, which draws later under
            // LessEqual. WIPEOUT_DEPTH_BIAS_QUANTA is the budget the
            // block-text regression asserts against if a bias ever
            // returns.
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: msaa_samples(),
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        fragment: Some(wgpu::FragmentState {
            module: &wipeout_shader,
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
    (wipeout_bgl1, wipeout_pipeline)
}

/// The layout of an image's own data, and the pipeline.
pub(super) fn image_pipeline(
    setup: &PipelineSetup<'_>,
) -> (wgpu::BindGroupLayout, wgpu::RenderPipeline) {
    let PipelineSetup { device, format, frame_bgl, content_stencil } = *setup;
    let image_bgl1 = crate::scene::pipeline::shared_bind_group_layout(device, &wgpu::BindGroupLayoutDescriptor {
        label: Some("image.bgl1"),
        entries: &[
            // binding 0: texture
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
            // binding 1: sampler
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            // binding 2: ImageParams uniform (read in vertex for the
            // draw-order z bias and in fragment for opacity).
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    });

    let image_layout = crate::scene::pipeline::shared_pipeline_layout(device, &wgpu::PipelineLayoutDescriptor {
        label: Some("image.pipeline_layout"),
        bind_group_layouts: &[frame_bgl, &image_bgl1].map(Some),
        immediate_size: 0,
    });

    let image_shader = crate::scene::pipeline::shared_shader_module(device, wgpu::ShaderModuleDescriptor {
        label: Some("image.shader"),
        source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(draw_order_shader!(
            "image.wgsl"
        ))),
    });

    let image_pipeline = crate::scene::pipeline::shared_render_pipeline(device, &wgpu::RenderPipelineDescriptor {
        label: Some("image.pipeline"),
        layout: Some(&image_layout),
        vertex: wgpu::VertexState {
            module: &image_shader,
            entry_point: Some("vs_main"),
            buffers: &[
                image_gpu::ImageVertex::layout(),
                image_gpu::ImageInstance::layout(),
            ],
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
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: msaa_samples(),
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        fragment: Some(wgpu::FragmentState {
            module: &image_shader,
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
    (image_bgl1, image_pipeline)
}

/// The pipeline of the point cloud sprites, and what it draws.
pub(super) fn point_cloud_pipeline(
    setup: &PipelineSetup<'_>,
) -> (wgpu::RenderPipeline, point_cloud_gpu::PointCloudGpu) {
    let PipelineSetup { device, format, frame_bgl, content_stencil } = *setup;
    let point_cloud_bgl1 = point_cloud_gpu::params_layout(device);
    let point_cloud_layout = crate::scene::pipeline::shared_pipeline_layout(device, &wgpu::PipelineLayoutDescriptor {
        label: Some("point_cloud.pipeline_layout"),
        bind_group_layouts: &[frame_bgl, &point_cloud_bgl1].map(Some),
        immediate_size: 0,
    });
    let point_cloud_shader = crate::scene::pipeline::shared_shader_module(device, wgpu::ShaderModuleDescriptor {
        label: Some("point_cloud.shader"),
        source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(draw_order_shader!(
            "point_cloud.wgsl"
        ))),
    });
    let point_cloud_pipeline = crate::scene::pipeline::shared_render_pipeline(device, &wgpu::RenderPipelineDescriptor {
        label: Some("point_cloud.pipeline"),
        layout: Some(&point_cloud_layout),
        vertex: wgpu::VertexState {
            module: &point_cloud_shader,
            entry_point: Some("vs_main"),
            buffers: &[point_cloud_gpu::instance_layout()],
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
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: msaa_samples(),
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        fragment: Some(wgpu::FragmentState {
            module: &point_cloud_shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        multiview_mask: None,
        cache: None,
    });
    let gpu_point_clouds = point_cloud_gpu::PointCloudGpu::new(device, &point_cloud_bgl1);
    (point_cloud_pipeline, gpu_point_clouds)
}
