// The pipelines that draw meshes, their edges and shadows, and 3-D faces.

use super::builder::PipelineSetup;
use super::*;

/// The layout of a mesh material's textures and values.
pub(super) fn mesh_material_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    crate::scene::pipeline::shared_bind_group_layout(device, &wgpu::BindGroupLayoutDescriptor {
        label: Some("mesh.material.bgl"),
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
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 4,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 5,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 6,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 7,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 8,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 9,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 10,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 11,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 12,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 13,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 14,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 16,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}

/// The depth that meshes cast shadows with, for full and for plain vertices.
pub(super) struct ShadowPipelines {
    pub(super) shadow_pipeline: wgpu::RenderPipeline,
    pub(super) shadow_plain_pipeline: wgpu::RenderPipeline,
}

impl ShadowPipelines {
    pub(super) fn new(
        device: &wgpu::Device,
        shadow_frame_bgl: &wgpu::BindGroupLayout,
        mesh_material_bgl: &wgpu::BindGroupLayout,
    ) -> Self {
        let shadow_shader = crate::scene::pipeline::shared_shader_module(device, wgpu::ShaderModuleDescriptor {
            label: Some("shadow.shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
                "../../../../../src/shaders/shadow.wgsl"
            ))),
        });
        let shadow_layout = crate::scene::pipeline::shared_pipeline_layout(device, &wgpu::PipelineLayoutDescriptor {
            label: Some("shadow.pipeline_layout"),
            bind_group_layouts: &[shadow_frame_bgl, mesh_material_bgl].map(Some),
            immediate_size: 0,
        });
        let make_shadow_pipeline =
            |label: &'static str, vertex_layout: wgpu::VertexBufferLayout<'static>| {
                crate::scene::pipeline::shared_render_pipeline(device, &wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&shadow_layout),
                    vertex: wgpu::VertexState {
                        module: &shadow_shader,
                        entry_point: Some("vs_main"),
                        buffers: &[vertex_layout, mesh_gpu::MeshInstanceGpu::layout()],
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                    },
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        cull_mode: None,
                        ..Default::default()
                    },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: wgpu::TextureFormat::Depth32Float,
                        depth_write_enabled: Some(true),
                        depth_compare: Some(wgpu::CompareFunction::LessEqual),
                        stencil: wgpu::StencilState::default(),
                        bias: wgpu::DepthBiasState {
                            constant: 2,
                            slope_scale: 2.0,
                            clamp: 0.0,
                        },
                    }),
                    multisample: wgpu::MultisampleState::default(),
                    fragment: None,
                    multiview_mask: None,
                    cache: None,
                })
            };
        Self {
            shadow_pipeline: make_shadow_pipeline(
                "shadow.pipeline",
                mesh_gpu::MeshVertex::layout(),
            ),
            shadow_plain_pipeline: make_shadow_pipeline(
                "shadow.plain.pipeline",
                mesh_gpu::MeshPlainVertex::layout(),
            ),
        }
    }
}

/// The solids and meshes. A `plain` pipeline takes the vertices of a mesh
/// without textures.
pub(super) struct MeshPipelines {
    pub(super) mesh_pipeline: wgpu::RenderPipeline,
    pub(super) mesh_plain_pipeline: wgpu::RenderPipeline,
    /// Depth-write-disabled variant of `mesh_pipeline` for non-opaque solids.
    pub(super) mesh_transparent_pipeline: wgpu::RenderPipeline,
    pub(super) mesh_plain_transparent_pipeline: wgpu::RenderPipeline,
    pub(super) mesh_selected_pipeline: wgpu::RenderPipeline,
    pub(super) mesh_plain_selected_pipeline: wgpu::RenderPipeline,
    pub(super) mesh_hover_pipeline: wgpu::RenderPipeline,
    pub(super) mesh_plain_hover_pipeline: wgpu::RenderPipeline,
    /// Wireframe variant of the mesh pipeline (LineList topology, same
    /// vertex layout / shader). Used when the active render mode is
    /// Wireframe 2D or Wireframe 3D so 3D solids draw as their
    /// triangle edges instead of filled faces.
    pub(super) mesh_wireframe_pipeline: wgpu::RenderPipeline,
    /// Edge pipeline that forces black, for the edge overlay in filled modes.
    pub(super) mesh_edge_black_pipeline: wgpu::RenderPipeline,
    /// HiddenLine's occluded edges: only where something nearer is drawn
    /// (`Greater`, no depth write), dashed in screen space.
    pub(super) mesh_occluded_pipeline: wgpu::RenderPipeline,
    pub(super) silhouette_pipeline: wgpu::RenderPipeline,
    pub(super) silhouette_black_pipeline: wgpu::RenderPipeline,
    /// Depth-only variant of the mesh pipeline (TriangleList, no color
    /// writes, writes depth). Used in HiddenLine mode so 3D solids
    /// occlude wires behind them without painting visible pixels.
    pub(super) mesh_depth_pipeline: wgpu::RenderPipeline,
    pub(super) mesh_plain_depth_pipeline: wgpu::RenderPipeline,
    pub(super) mesh_occluder_pipeline: wgpu::RenderPipeline,
    pub(super) mesh_plain_occluder_pipeline: wgpu::RenderPipeline,
}

impl MeshPipelines {
    pub(super) fn new(
        setup: &PipelineSetup<'_>,
        mesh_material_bgl: &wgpu::BindGroupLayout,
    ) -> Self {
        let PipelineSetup { device, frame_bgl, .. } = *setup;
        let mesh_shader = crate::scene::pipeline::shared_shader_module(device, wgpu::ShaderModuleDescriptor {
            label: Some("mesh.shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(draw_order_shader!(
                "mesh.wgsl"
            ))),
        });
        let mesh_layout = crate::scene::pipeline::shared_pipeline_layout(device, &wgpu::PipelineLayoutDescriptor {
            label: Some("mesh.pipeline_layout"),
            bind_group_layouts: &[frame_bgl, mesh_material_bgl].map(Some),
            immediate_size: 0,
        });
        let (layout, shader) = (&mesh_layout, &mesh_shader);
        let [
            mesh_pipeline,
            mesh_plain_pipeline,
            mesh_transparent_pipeline,
            mesh_plain_transparent_pipeline,
            mesh_depth_pipeline,
            mesh_plain_depth_pipeline,
        ] = fill_pipelines(setup, layout, shader);
        let [
            mesh_selected_pipeline,
            mesh_plain_selected_pipeline,
            mesh_hover_pipeline,
            mesh_plain_hover_pipeline,
        ] = highlight_pipelines(setup, layout, shader);
        let [mesh_wireframe_pipeline, mesh_edge_black_pipeline, mesh_occluded_pipeline] =
            edge_pipelines(setup, layout, shader);
        let [silhouette_pipeline, silhouette_black_pipeline] = silhouette_pipelines(setup);
        let [mesh_occluder_pipeline, mesh_plain_occluder_pipeline] =
            occluder_pipelines(device, layout, shader);
        Self {
            mesh_pipeline,
            mesh_plain_pipeline,
            mesh_transparent_pipeline,
            mesh_plain_transparent_pipeline,
            mesh_selected_pipeline,
            mesh_plain_selected_pipeline,
            mesh_hover_pipeline,
            mesh_plain_hover_pipeline,
            mesh_wireframe_pipeline,
            mesh_edge_black_pipeline,
            mesh_occluded_pipeline,
            silhouette_pipeline,
            silhouette_black_pipeline,
            mesh_depth_pipeline,
            mesh_plain_depth_pipeline,
            mesh_occluder_pipeline,
            mesh_plain_occluder_pipeline,
        }
    }
}

/// The faces: opaque, see-through and depth only, each for full and for plain
/// vertices.
fn fill_pipelines(
    setup: &PipelineSetup<'_>,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
) -> [wgpu::RenderPipeline; 6] {
    let PipelineSetup { device, format, content_stencil, .. } = *setup;
    let make_fill_pipeline =
        |label: &'static str, compact: bool, depth_write: bool, painted: bool| {
            let (entry, vertex_layout) = if compact {
                ("vs_main_plain", mesh_gpu::MeshPlainVertex::layout())
            } else {
                ("vs_main", mesh_gpu::MeshVertex::layout())
            };
            crate::scene::pipeline::shared_render_pipeline(device, &wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some(entry),
                    buffers: &[vertex_layout, mesh_gpu::MeshInstanceGpu::layout()],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None, // two-sided: ACIS import winding is unreliable
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth24PlusStencil8,
                    depth_write_enabled: Some(depth_write),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: content_stencil.clone(),
                    bias: wgpu::DepthBiasState {
                        constant: 1,
                        slope_scale: 1.0,
                        clamp: 0.0,
                    },
                }),
                multisample: wgpu::MultisampleState {
                    count: msaa_samples(),
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: painted.then_some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: if painted {
                            wgpu::ColorWrites::ALL
                        } else {
                            wgpu::ColorWrites::empty()
                        },
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                multiview_mask: None,
                cache: None,
            })
        };
    [
        make_fill_pipeline("mesh.pipeline", false, true, true),
        make_fill_pipeline("mesh.plain.pipeline", true, true, true),
        // Transparent variant — identical to `mesh_pipeline` but with depth
        // writes disabled. Non-opaque solids are drawn after the opaque fills
        // with this pipeline so they blend over the geometry behind them (which
        // has already written depth) instead of erasing it.
        make_fill_pipeline("mesh.transparent.pipeline", false, false, true),
        make_fill_pipeline("mesh.plain.transparent.pipeline", true, false, true),
        // Depth-only variant — TriangleList, back-face culling stays on
        // (we only want front-facing fragments to write depth so wires
        // on the far side of the mesh stay hidden), `write_mask` zero
        // so no fragment ever reaches the colour buffer.
        make_fill_pipeline("mesh.depth.pipeline", false, true, false),
        make_fill_pipeline("mesh.plain.depth.pipeline", true, true, false),
    ]
}

/// Highlight variants reuse the resident mesh buffers and differ only in
/// their fixed fragment tint. No selected mesh geometry is re-uploaded.
fn highlight_pipelines(
    setup: &PipelineSetup<'_>,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
) -> [wgpu::RenderPipeline; 4] {
    let PipelineSetup { device, format, content_stencil, .. } = *setup;
    let make_mesh_highlight_pipeline =
        |label: &'static str,
         vertex_entry: &'static str,
         vertex_layout: wgpu::VertexBufferLayout<'static>,
         fragment_entry: &'static str| {
            crate::scene::pipeline::shared_render_pipeline(device, &wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some(vertex_entry),
                    buffers: &[vertex_layout, mesh_gpu::MeshInstanceGpu::layout()],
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
                    module: shader,
                    entry_point: Some(fragment_entry),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                multiview_mask: None,
                cache: None,
            })
        };
    [
        make_mesh_highlight_pipeline(
            "mesh.highlight.session.selection_set.selected.pipeline",
            "vs_main",
            mesh_gpu::MeshVertex::layout(),
            "fs_highlight_selected",
        ),
        make_mesh_highlight_pipeline(
            "mesh.plain.highlight.session.selection_set.selected.pipeline",
            "vs_main_plain",
            mesh_gpu::MeshPlainVertex::layout(),
            "fs_highlight_selected",
        ),
        make_mesh_highlight_pipeline(
            "mesh.highlight.hover.pipeline",
            "vs_main",
            mesh_gpu::MeshVertex::layout(),
            "fs_highlight_hover",
        ),
        make_mesh_highlight_pipeline(
            "mesh.plain.highlight.hover.pipeline",
            "vs_main_plain",
            mesh_gpu::MeshPlainVertex::layout(),
            "fs_highlight_hover",
        ),
    ]
}

/// Wireframe variant — same shader / vertex layout / depth state,
/// only the input topology changes (LineList) and back-face
/// culling drops out (each triangle edge is shared between two
/// faces, one of which would otherwise hide the edge).
/// Edge/wireframe pipeline (LineList). `fs_edge` outputs the flat entity
/// colour — no lighting — for the lines-only modes. A `fs_edge_black`
/// twin (below) forces black for the edge overlay in filled modes.
fn edge_pipelines(
    setup: &PipelineSetup<'_>,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
) -> [wgpu::RenderPipeline; 3] {
    let PipelineSetup { device, format, content_stencil, .. } = *setup;
    let make_edge_pipeline =
        |label: &'static str,
         vs: &'static str,
         fs: &'static str,
         vertex_layout: wgpu::VertexBufferLayout<'static>,
         depth_compare: wgpu::CompareFunction| {
            crate::scene::pipeline::shared_render_pipeline(device, &wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some(vs),
                    buffers: &[vertex_layout, mesh_gpu::MeshInstanceGpu::layout()],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::LineList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth24PlusStencil8,
                    // The occluded pass reads the depth the visible
                    // edges wrote and leaves it as it is.
                    depth_write_enabled: Some(
                        depth_compare == wgpu::CompareFunction::LessEqual,
                    ),
                    depth_compare: Some(depth_compare),
                    stencil: content_stencil.clone(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: msaa_samples(),
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some(fs),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                multiview_mask: None,
                cache: None,
            })
        };
    [
        make_edge_pipeline(
            "mesh.wireframe.pipeline",
            "vs_edge",
            "fs_edge",
            mesh_gpu::MeshVertex::edge_layout(),
            wgpu::CompareFunction::LessEqual,
        ),
        make_edge_pipeline(
            "mesh.edge_black.pipeline",
            "vs_edge",
            "fs_edge_black",
            mesh_gpu::MeshVertex::edge_layout(),
            wgpu::CompareFunction::LessEqual,
        ),
        make_edge_pipeline(
            "mesh.occluded.pipeline",
            "vs_edge_occluded",
            "fs_edge_occluded",
            mesh_gpu::MeshVertex::edge_layout(),
            wgpu::CompareFunction::Greater,
        ),
    ]
}

/// The outlines of curved solids, in colour and in black.
fn silhouette_pipelines(setup: &PipelineSetup<'_>) -> [wgpu::RenderPipeline; 2] {
    let PipelineSetup { device, format, frame_bgl, content_stencil } = *setup;
    let silhouette_shader = crate::scene::pipeline::shared_shader_module(device, wgpu::ShaderModuleDescriptor {
        label: Some("mesh.silhouette.shader"),
        source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(draw_order_shader!(
            "silhouette.wgsl"
        ))),
    });
    let silhouette_layout = crate::scene::pipeline::shared_pipeline_layout(device, &wgpu::PipelineLayoutDescriptor {
        label: Some("mesh.silhouette.layout"),
        bind_group_layouts: &[Some(frame_bgl)],
        immediate_size: 0,
    });
    let make_silhouette_pipeline = |label: &'static str, fragment: &'static str| {
        crate::scene::pipeline::shared_render_pipeline(device, &wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&silhouette_layout),
            vertex: wgpu::VertexState {
                module: &silhouette_shader,
                entry_point: Some("vs_main"),
                buffers: &[
                    mesh_gpu::SilhouetteVertex::layout(),
                    mesh_gpu::SilhouetteInstance::layout(),
                ],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::LineList,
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
                module: &silhouette_shader,
                entry_point: Some(fragment),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        })
    };
    [
        make_silhouette_pipeline("mesh.silhouette.pipeline", "fs_main"),
        make_silhouette_pipeline("mesh.silhouette_black.pipeline", "fs_black"),
    ]
}

/// The depth of the filled meshes alone, for `behind_meshes` in
/// draw_order.wgsl: one sample per pixel, no colour. The faces are
/// pushed back by a few pixels of their own slope, so a line or a fill
/// lying on a face, as wide as that, is not behind it (#3119).
fn occluder_pipelines(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
) -> [wgpu::RenderPipeline; 2] {
    let make_mesh_occluder_pipeline = |label: &str, entry: &str, compact: bool| {
        let vertex_layout = if compact {
            mesh_gpu::MeshPlainVertex::layout()
        } else {
            mesh_gpu::MeshVertex::layout()
        };
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some(entry),
                buffers: &[vertex_layout, mesh_gpu::MeshInstanceGpu::layout()],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: MESH_DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState {
                    constant: 2,
                    slope_scale: 4.0,
                    clamp: 0.0,
                },
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: None,
            multiview_mask: None,
            cache: None,
        })
    };
    [
        make_mesh_occluder_pipeline("mesh.occluder.pipeline", "vs_main", false),
        make_mesh_occluder_pipeline("mesh.plain.occluder.pipeline", "vs_main_plain", true),
    ]
}

/// The 3-D faces, on their own and in block references.
pub(super) struct Face3DPipelines {
    pub(super) face3d_pipeline: wgpu::RenderPipeline,
    pub(super) block_face3d_pipeline: wgpu::RenderPipeline,
    /// Depth-only variant of the face3d pipeline (no color writes,
    /// writes depth). Paired with `mesh_depth_pipeline` for HiddenLine.
    pub(super) face3d_depth_pipeline: wgpu::RenderPipeline,
    pub(super) block_face3d_depth_pipeline: wgpu::RenderPipeline,
    /// See-through 3-D faces: colour without depth.
    pub(super) face3d_see_through_pipeline: wgpu::RenderPipeline,
    pub(super) block_face3d_see_through_pipeline: wgpu::RenderPipeline,
    /// The 3-D faces in `mesh_depth_view`, beside the filled meshes.
    pub(super) face3d_occluder_pipeline: wgpu::RenderPipeline,
    pub(super) block_face3d_occluder_pipeline: wgpu::RenderPipeline,
}

impl Face3DPipelines {
    pub(super) fn new(setup: &PipelineSetup<'_>) -> Self {
        let shaders = FaceShaders::of(setup);
        let painted = |label, in_blocks, depth_only| {
            shaders.painted(setup, label, in_blocks, depth_only)
        };
        let variant = |label, in_blocks, occluder| {
            shaders.variant(setup, label, in_blocks, occluder)
        };
        Self {
            face3d_pipeline: painted("face3d.pipeline", false, false),
            block_face3d_pipeline: painted("block_face3d.pipeline", true, false),
            face3d_depth_pipeline: painted("face3d.depth.pipeline", false, true),
            block_face3d_depth_pipeline: painted("block_face3d.depth.pipeline", true, true),
            face3d_see_through_pipeline: variant("face3d.see_through.pipeline", false, false),
            block_face3d_see_through_pipeline: variant(
                "block_face3d.see_through.pipeline",
                true,
                false,
            ),
            face3d_occluder_pipeline: variant("face3d.occluder.pipeline", false, true),
            block_face3d_occluder_pipeline: variant("block_face3d.occluder.pipeline", true, true),
        }
    }
}

struct FaceShaders {
    layout: wgpu::PipelineLayout,
    faces: wgpu::ShaderModule,
    /// For the faces of block references.
    block_faces: wgpu::ShaderModule,
}

impl FaceShaders {
    fn of(setup: &PipelineSetup<'_>) -> Self {
        let PipelineSetup { device, frame_bgl, .. } = *setup;
        let face3d_shader = crate::scene::pipeline::shared_shader_module(device, wgpu::ShaderModuleDescriptor {
            label: Some("face3d.shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(draw_order_shader!(
                "face3d.wgsl"
            ))),
        });
        let block_face3d_shader = crate::scene::pipeline::shared_shader_module(device, wgpu::ShaderModuleDescriptor {
            label: Some("block_face3d.shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(draw_order_shader!(
                "block_face3d.wgsl"
            ))),
        });

        let face3d_layout = crate::scene::pipeline::shared_pipeline_layout(device, &wgpu::PipelineLayoutDescriptor {
            label: Some("face3d.pipeline_layout"),
            bind_group_layouts: &[frame_bgl].map(Some),
            immediate_size: 0,
        });
        Self { layout: face3d_layout, faces: face3d_shader, block_faces: block_face3d_shader }
    }

    /// The faces in colour, or depth only — write_mask zero, no blend. The face3d
    /// shader still runs but its colour output is discarded, so we
    /// get a pure depth prepass for HiddenLine.
    fn painted(
        &self,
        setup: &PipelineSetup<'_>,
        label: &'static str,
        in_blocks: bool,
        depth_only: bool,
    ) -> wgpu::RenderPipeline {
        let PipelineSetup { device, format, content_stencil, .. } = *setup;
        let shader = if in_blocks {
            &self.block_faces
        } else {
            &self.faces
        };
        let buffers = [
            face3d_gpu::Face3DVertex::layout(),
            face3d_gpu::Face3DInstance::layout(),
        ];
        crate::scene::pipeline::shared_render_pipeline(device, &wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&self.layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some("vs_main"),
                buffers: &buffers[..if in_blocks { 2 } else { 1 }],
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
                count: msaa_samples(),
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: (!depth_only).then_some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: if depth_only {
                        wgpu::ColorWrites::empty()
                    } else {
                        wgpu::ColorWrites::ALL
                    },
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        })
    }

    /// The other two ways the 3-D faces are drawn. See-through ones paint and
    /// leave no depth, as see-through meshes do, so what is drawn after them
    /// shows behind them too. The opaque ones go with the filled meshes into
    /// the depth that hides 2D (`occluder_pipelines`).
    fn variant(
        &self,
        setup: &PipelineSetup<'_>,
        label: &'static str,
        in_blocks: bool,
        occluder: bool,
    ) -> wgpu::RenderPipeline {
        let PipelineSetup { device, format, content_stencil, .. } = *setup;
        let shader = if in_blocks {
            &self.block_faces
        } else {
            &self.faces
        };
        let buffers = [
            face3d_gpu::Face3DVertex::layout(),
            face3d_gpu::Face3DInstance::layout(),
        ];
        let color = [Some(wgpu::ColorTargetState {
            format,
            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
            write_mask: wgpu::ColorWrites::ALL,
        })];
        crate::scene::pipeline::shared_render_pipeline(device, &wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&self.layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some("vs_main"),
                buffers: &buffers[..if in_blocks { 2 } else { 1 }],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: if occluder {
                    MESH_DEPTH_FORMAT
                } else {
                    wgpu::TextureFormat::Depth24PlusStencil8
                },
                depth_write_enabled: Some(occluder),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: if occluder {
                    wgpu::StencilState::default()
                } else {
                    content_stencil.clone()
                },
                bias: wgpu::DepthBiasState {
                    constant: if occluder { 2 } else { 1 },
                    slope_scale: if occluder { 4.0 } else { 1.0 },
                    clamp: 0.0,
                },
            }),
            multisample: wgpu::MultisampleState {
                count: if occluder { 1 } else { msaa_samples() },
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            fragment: (!occluder).then(|| wgpu::FragmentState {
                module: shader,
                entry_point: Some("fs_main"),
                targets: &color,
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        })
    }
}
