// The pipelines that draw lines and plain points.

use super::builder::PipelineSetup;
use super::*;

/// The lines of the drawing.
pub(super) struct WirePipelines {
    pub(super) wire_pipeline: wgpu::RenderPipeline,
    /// `wire_pipeline` for the see-through lines, drawn after the text.
    pub(super) wire_see_through_pipeline: wgpu::RenderPipeline,
    /// `wire_pipeline` for the selection pass: [`SELECTION_PULL`].
    pub(super) wire_selection_pipeline: wgpu::RenderPipeline,
    /// Black-fragment variant of `wire_pipeline` for 3D mesh outline edges in
    /// filled render modes.
    pub(super) wire_black_pipeline: wgpu::RenderPipeline,
    /// Same shader as wire_pipeline but depth_compare=Greater, depth_write_enabled=false.
    /// Used to draw ghost copies of selected wires through occluding geometry.
    pub(super) wire_xray_pipeline: wgpu::RenderPipeline,
    /// Sample-count-one preview pipeline composited after the cached scene blit.
    pub(super) wire_preview_overlay_pipeline: wgpu::RenderPipeline,
}

impl WirePipelines {
    pub(super) fn new(
        setup: &PipelineSetup<'_>,
        wire_mode: wire_gpu::WirePipelineMode,
        wire_layout: &wgpu::PipelineLayout,
    ) -> Self {
        let PipelineSetup { device, format, content_stencil, .. } = *setup;
        let wire_shader = crate::scene::pipeline::shared_shader_module(device, wgpu::ShaderModuleDescriptor {
            label: Some("wire.shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(match wire_mode {
                wire_gpu::WirePipelineMode::IndexedStorage => {
                    draw_order_shader!("wire_indexed.wgsl")
                }
                wire_gpu::WirePipelineMode::Packed => draw_order_shader!("wire.wgsl"),
            })),
        });
        let make_wire_pipeline = |label: &'static str, selection_pull: f64, fragment_options| {
            crate::scene::pipeline::shared_render_pipeline(device, &wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(wire_layout),
                vertex: wgpu::VertexState {
                    module: &wire_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[wire_mode.layout()],
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &[("selection_pull", selection_pull)],
                        ..Default::default()
                    },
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
                    module: &wire_shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: fragment_options,
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let wire_pipeline = make_wire_pipeline("wire.pipeline", 0.0, solid_lines_options());
        let wire_see_through_pipeline =
            make_wire_pipeline("wire.see_through.pipeline", 0.0, see_through_lines_options());
        // The selection pass draws highlighted lines a pixel in front of
        // where they lie (`SELECTION_PULL`).
        let wire_selection_pipeline = make_wire_pipeline(
            "wire.selection.pipeline",
            SELECTION_PULL,
            wgpu::PipelineCompilationOptions::default(),
        );
        let make_variant = |label: &'static str,
                            fragment: &'static str,
                            depth_write: bool,
                            depth_compare: wgpu::CompareFunction,
                            fragment_options| {
            crate::scene::pipeline::shared_render_pipeline(device, &wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(wire_layout),
                vertex: wgpu::VertexState {
                    module: &wire_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[wire_mode.layout()],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth24PlusStencil8,
                    depth_write_enabled: Some(depth_write),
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
                    module: &wire_shader,
                    entry_point: Some(fragment),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: fragment_options,
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        // Black variant of `wire_pipeline` — same geometry/depth, black fragment
        // — for 3D mesh outline edges in filled modes (see the wire draw loop).
        let wire_black_pipeline = make_variant(
            "wire.black.pipeline",
            "fs_black",
            true,
            wgpu::CompareFunction::LessEqual,
            wgpu::PipelineCompilationOptions::default(),
        );
        // Selection overlay variant: renders selected wires on top of everything
        // (depth_compare=Always), without writing depth. Ensures selected entities
        // are always fully visible regardless of occluding geometry.
        let wire_xray_pipeline = make_variant(
            "wire_xray.pipeline",
            "fs_main",
            false,
            wgpu::CompareFunction::Always,
            over_meshes_options(),
        );
        let wire_preview_overlay_pipeline = preview_pipeline(
            device,
            format,
            "wire_preview_overlay.pipeline",
            wire_layout,
            &wire_shader,
            &[wire_mode.layout()],
        );
        Self {
            wire_pipeline,
            wire_see_through_pipeline,
            wire_selection_pipeline,
            wire_black_pipeline,
            wire_xray_pipeline,
            wire_preview_overlay_pipeline,
        }
    }
}

/// The drawing's plain points, matching the wires' three.
pub(super) struct PointPipelines {
    pub(super) point_pipeline: wgpu::RenderPipeline,
    pub(super) point_selection_pipeline: wgpu::RenderPipeline,
    pub(super) point_xray_pipeline: wgpu::RenderPipeline,
}

impl PointPipelines {
    /// The plain points: the wires' packed shader, whichever one the wires
    /// themselves use, with a vertex stage that takes a point.
    pub(super) fn new(setup: &PipelineSetup<'_>, point_glyph_bgl: &wgpu::BindGroupLayout) -> Self {
        let PipelineSetup { device, format, frame_bgl, content_stencil } = *setup;
        let point_layout = crate::scene::pipeline::shared_pipeline_layout(device, &wgpu::PipelineLayoutDescriptor {
            label: Some("points.pipeline_layout"),
            bind_group_layouts: &[Some(frame_bgl), Some(point_glyph_bgl)],
            immediate_size: 0,
        });
        let point_shader = crate::scene::pipeline::shared_shader_module(device, wgpu::ShaderModuleDescriptor {
            label: Some("points.shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(draw_order_shader!("wire.wgsl"))),
        });
        let make_point_pipeline = |label: &'static str, selection_pull: f64, on_top: bool| {
            crate::scene::pipeline::shared_render_pipeline(device, &wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&point_layout),
                vertex: wgpu::VertexState {
                    module: &point_shader,
                    entry_point: Some("vs_point"),
                    buffers: &[super::point_gpu::PointInstance::layout()],
                    compilation_options: wgpu::PipelineCompilationOptions {
                        constants: &[("selection_pull", selection_pull)],
                        ..Default::default()
                    },
                },
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    cull_mode: None,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth24PlusStencil8,
                    depth_write_enabled: Some(!on_top),
                    depth_compare: Some(if on_top {
                        wgpu::CompareFunction::Always
                    } else {
                        wgpu::CompareFunction::LessEqual
                    }),
                    stencil: content_stencil.clone(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: msaa_samples(),
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                fragment: Some(wgpu::FragmentState {
                    module: &point_shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: if on_top {
                        over_meshes_options()
                    } else {
                        wgpu::PipelineCompilationOptions::default()
                    },
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let point_pipeline = make_point_pipeline("points.pipeline", 0.0, false);
        let point_selection_pipeline =
            make_point_pipeline("points.selection.pipeline", SELECTION_PULL, false);
        let point_xray_pipeline = make_point_pipeline("points.xray.pipeline", 0.0, true);
        Self { point_pipeline, point_selection_pipeline, point_xray_pipeline }
    }
}

/// The lines of block references, drawn at every placement of a definition.
pub(super) struct BlockWirePipelines {
    pub(super) block_wire_pipeline: wgpu::RenderPipeline,
    pub(super) block_wire_see_through_pipeline: wgpu::RenderPipeline,
    /// The two above for a run of batches; `None` where the device has none.
    pub(super) block_run_pipelines: Option<[wgpu::RenderPipeline; 2]>,
    /// `block_wire_pipeline` for the selection pass: [`SELECTION_PULL`].
    pub(super) block_wire_selection_pipeline: wgpu::RenderPipeline,
    pub(super) block_wire_black_pipeline: wgpu::RenderPipeline,
    pub(super) block_wire_xray_pipeline: wgpu::RenderPipeline,
    /// Sample-count-one twins of the block-wire / circle / ellipse / glyph
    /// pipelines, so previews holding those also stay in the direct overlay.
    pub(super) block_wire_preview_overlay_pipeline: wgpu::RenderPipeline,
}

impl BlockWirePipelines {
    pub(super) fn new(
        setup: &PipelineSetup<'_>,
        wire_mode: wire_gpu::WirePipelineMode,
        block_wire_layout: &wgpu::PipelineLayout,
    ) -> Self {
        let PipelineSetup { device, format, frame_bgl, content_stencil } = *setup;
        let block_wire_shader = block_wire_shader(device, wire_mode);
        let block_wire_buffers: &[wgpu::VertexBufferLayout<'_>] = if wire_mode.uses_storage() {
            &[wire_gpu::BlockWireInstance::layout()]
        } else {
            &[
                wire_gpu::BlockWireVertex::layout(),
                wire_gpu::BlockWireInstance::layout(),
            ]
        };
        let make_block_pipeline =
            |label: &'static str,
             (layout, vertex, buffers): (&wgpu::PipelineLayout, &'static str, &[wgpu::VertexBufferLayout<'_>]),
             fragment: &'static str,
             depth_write_enabled: bool,
             depth_compare: wgpu::CompareFunction,
             selection_pull: f64,
             fragment_options: wgpu::PipelineCompilationOptions<'static>| {
                crate::scene::pipeline::shared_render_pipeline(device, &wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(layout),
                    vertex: wgpu::VertexState {
                        module: &block_wire_shader,
                        entry_point: Some(vertex),
                        // Storage mode has no geometry vertex buffer: the
                        // instances become slot 0 and the segments arrive through
                        // the bind group.
                        buffers,
                        compilation_options: wgpu::PipelineCompilationOptions {
                            constants: &[("selection_pull", selection_pull)],
                            ..Default::default()
                        },
                    },
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        cull_mode: None,
                        ..Default::default()
                    },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: wgpu::TextureFormat::Depth24PlusStencil8,
                        depth_write_enabled: Some(depth_write_enabled),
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
                        module: &block_wire_shader,
                        entry_point: Some(fragment),
                        targets: &[Some(wgpu::ColorTargetState {
                            format,
                            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                        compilation_options: fragment_options,
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            };
        let make_block_wire_pipeline = |label, fragment, write, compare, pull, options| {
            let vertex = (block_wire_layout, "vs_main", block_wire_buffers);
            make_block_pipeline(label, vertex, fragment, write, compare, pull, options)
        };
        let block_wire_pipeline = make_block_wire_pipeline(
            "block_wire.pipeline",
            "fs_main",
            true,
            wgpu::CompareFunction::LessEqual,
            0.0,
            solid_lines_options(),
        );
        let block_wire_see_through_pipeline = make_block_wire_pipeline(
            "block_wire.see_through.pipeline",
            "fs_main",
            true,
            wgpu::CompareFunction::LessEqual,
            0.0,
            see_through_lines_options(),
        );
        let block_run_pipelines = (wire_mode.uses_storage() && block_runs::supported(device)).then(|| {
            let run_bgl = block_runs::layout(device);
            let layout = block_run_layout(device, frame_bgl, &run_bgl);
            [
                ("block_wire_run.pipeline", solid_lines_options()),
                ("block_wire_run.see_through.pipeline", see_through_lines_options()),
            ]
            .map(|(label, options)| {
                make_block_pipeline(
                    label,
                    (&layout, "vs_run", &[]),
                    "fs_main",
                    true,
                    wgpu::CompareFunction::LessEqual,
                    0.0,
                    options,
                )
            })
        });
        let block_wire_selection_pipeline = make_block_wire_pipeline(
            "block_wire.selection.pipeline",
            "fs_main",
            true,
            wgpu::CompareFunction::LessEqual,
            SELECTION_PULL,
            wgpu::PipelineCompilationOptions::default(),
        );
        let block_wire_black_pipeline = make_block_wire_pipeline(
            "block_wire.black.pipeline",
            "fs_black",
            true,
            wgpu::CompareFunction::LessEqual,
            0.0,
            wgpu::PipelineCompilationOptions::default(),
        );
        let block_wire_xray_pipeline = make_block_wire_pipeline(
            "block_wire.xray.pipeline",
            "fs_main",
            false,
            wgpu::CompareFunction::Always,
            0.0,
            over_meshes_options(),
        );
        let block_wire_preview_overlay_pipeline = preview_pipeline(
            device,
            format,
            "block_wire_preview_overlay.pipeline",
            block_wire_layout,
            &block_wire_shader,
            block_wire_buffers,
        );
        Self {
            block_wire_pipeline,
            block_wire_see_through_pipeline,
            block_run_pipelines,
            block_wire_selection_pipeline,
            block_wire_black_pipeline,
            block_wire_xray_pipeline,
            block_wire_preview_overlay_pipeline,
        }
    }
}

fn block_wire_shader(
    device: &wgpu::Device,
    wire_mode: wire_gpu::WirePipelineMode,
) -> wgpu::ShaderModule {
    crate::scene::pipeline::shared_shader_module(device, wgpu::ShaderModuleDescriptor {
        label: Some("block_wire.shader"),
        source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(
            if wire_mode.uses_storage() {
                draw_order_shader!("block_wire_storage.wgsl")
            } else {
                draw_order_shader!("block_wire.wgsl")
            },
        )),
    })
}

fn block_run_layout(
    device: &wgpu::Device,
    frame_bgl: &wgpu::BindGroupLayout,
    run_bgl: &wgpu::BindGroupLayout,
) -> wgpu::PipelineLayout {
    crate::scene::pipeline::shared_pipeline_layout(device, &wgpu::PipelineLayoutDescriptor {
        label: Some("block_wire_run.pipeline_layout"),
        bind_group_layouts: &[Some(frame_bgl), Some(run_bgl)],
        immediate_size: 0,
    })
}

/// Sample-count-one, depth-free twin for the direct preview overlay,
/// so a preview holding block references no longer re-renders the
/// whole drawing on every cursor move.
fn preview_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    label: &'static str,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    buffers: &[wgpu::VertexBufferLayout<'_>],
) -> wgpu::RenderPipeline {
    crate::scene::pipeline::shared_render_pipeline(device, &wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            buffers,
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            cull_mode: None,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: over_meshes_options(),
        }),
        multiview_mask: None,
        cache: None,
    })
}
