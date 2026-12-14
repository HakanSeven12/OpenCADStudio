//! GPU-instanced analytical circle buffer & pipeline layout.
//!
//! Renders 2D/planar circles as analytical screen/plane-aligned quads with
//! screen-space derivative anti-aliasing. Each circle is a single instance
//! (6 vertices for a 2-triangle quad), eliminating CPU re-tessellation on zoom
//! and providing infinite visual smoothness.

use iced::wgpu;
pub use crate::entities::circle::ANALYTIC_MAX_RADIUS;

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CircleInstance {
    pub center_high: [f32; 3],
    pub start_width: f32,
    pub center_low: [f32; 3],
    pub radius: f32,
    pub axis_x: [f32; 3],
    pub start_angle: f32,
    pub axis_y: [f32; 3],
    pub end_angle: f32,
    pub color: [f32; 4],
    /// `[half_width, pattern_length, draw_depth, end_width]`
    pub params: [f32; 4],
    pub pat0: [f32; 4],
    pub pat1: [f32; 4],
    /// `[bg_rule, 0, 0, 0]`: how the view's background resolves `color`
    /// (`wire_gpu::bg_rule_of`).
    pub extra: [f32; 4],
}

impl CircleInstance {
    pub fn layout<'a>() -> wgpu::VertexBufferLayout<'a> {
        const ATTRS: &[wgpu::VertexAttribute] = &[
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(CircleInstance, center_high) as u64,
                shader_location: 0,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(CircleInstance, center_low) as u64,
                shader_location: 1,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(CircleInstance, axis_x) as u64,
                shader_location: 2,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(CircleInstance, axis_y) as u64,
                shader_location: 3,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(CircleInstance, color) as u64,
                shader_location: 4,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(CircleInstance, params) as u64,
                shader_location: 5,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(CircleInstance, pat0) as u64,
                shader_location: 6,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(CircleInstance, pat1) as u64,
                shader_location: 7,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(CircleInstance, extra) as u64,
                shader_location: 8,
                format: wgpu::VertexFormat::Float32x4,
            },
        ];
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<CircleInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: ATTRS,
        }
    }
}

#[derive(Clone)]
pub struct CircleGpu {
    pub instance_buffer: wgpu::Buffer,
    pub instance_count: u32,
}

impl CircleGpu {
    pub fn from_instances(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        label: &str,
        instances: &[CircleInstance],
    ) -> Self {
        let instance_buffer = super::gpu_upload::upload_buffer(
            device,
            queue,
            label,
            instances,
            // COPY_SRC: a related viewport content copies it on the GPU.
            wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_SRC,
        );
        Self {
            instance_buffer,
            instance_count: instances.len() as u32,
        }
    }
}

/// Build the base and xray circle pipelines.
pub fn create_pipelines(
    device: &wgpu::Device,
    frame_bgl: &wgpu::BindGroupLayout,
    color_format: wgpu::TextureFormat,
    sample_count: u32,
    content_stencil: &wgpu::StencilState,
) -> (wgpu::RenderPipeline, wgpu::RenderPipeline) {
    let shader = crate::scene::pipeline::shared_shader_module(device, wgpu::ShaderModuleDescriptor {
        label: Some("circle.wgsl"),
        source: wgpu::ShaderSource::Wgsl(draw_order_shader!("circle.wgsl").into()),
    });
    let layout = crate::scene::pipeline::shared_pipeline_layout(device, &wgpu::PipelineLayoutDescriptor {
        label: Some("circle.pipeline.layout"),
        bind_group_layouts: &[Some(frame_bgl)],
        immediate_size: 0,
    });
    let circle_pipeline = crate::scene::pipeline::shared_render_pipeline(device, &wgpu::RenderPipelineDescriptor {
        label: Some("circle.pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[CircleInstance::layout()],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format: color_format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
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
            count: sample_count,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        multiview_mask: None,
        cache: None,
    });
    let circle_xray_pipeline = crate::scene::pipeline::shared_render_pipeline(device, &wgpu::RenderPipelineDescriptor {
        label: Some("circle_xray.pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[CircleInstance::layout()],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format: color_format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: super::over_meshes_options(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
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
            count: sample_count,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        multiview_mask: None,
        cache: None,
    });
    (circle_pipeline, circle_xray_pipeline)
}

/// Sample-count-one, depth-free circle pipeline for the direct preview overlay
/// drawn after the cached scene blit (a MOVE / COPY drag then never re-renders
/// the whole drawing just because the preview holds circles).
pub fn create_overlay_pipeline(
    device: &wgpu::Device,
    frame_bgl: &wgpu::BindGroupLayout,
    color_format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let shader = crate::scene::pipeline::shared_shader_module(device, wgpu::ShaderModuleDescriptor {
        label: Some("circle.overlay.wgsl"),
        source: wgpu::ShaderSource::Wgsl(draw_order_shader!("circle.wgsl").into()),
    });
    let layout = crate::scene::pipeline::shared_pipeline_layout(device, &wgpu::PipelineLayoutDescriptor {
        label: Some("circle.overlay.pipeline.layout"),
        bind_group_layouts: &[Some(frame_bgl)],
        immediate_size: 0,
    });
    crate::scene::pipeline::shared_render_pipeline(device, &wgpu::RenderPipelineDescriptor {
        label: Some("circle_preview_overlay.pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[CircleInstance::layout()],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format: color_format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: super::over_meshes_options(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

/// Helper to extract an analytical circle or circular arc instance from a single `TangentGeom`.
pub fn extract_circle_instance_from_geom(
    geom: &crate::scene::model::wire_model::TangentGeom,
    wire: &crate::scene::WireModel,
    draw_depth: f32,
) -> Option<CircleInstance> {
    extract_circle_instance_from_geom_indexed(geom, wire, draw_depth, 0)
}

/// Helper to extract an analytical circle or circular arc instance at a specific segment index.
pub fn extract_circle_instance_from_geom_indexed(
    geom: &crate::scene::model::wire_model::TangentGeom,
    wire: &crate::scene::WireModel,
    draw_depth: f32,
    geom_index: usize,
) -> Option<CircleInstance> {
    let (center, axis_x, axis_y, radius, start_angle, end_angle) = match *geom {
        crate::scene::model::wire_model::TangentGeom::Circle { center, radius } => (
            [center[0] as f64, center[1] as f64, center[2] as f64],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            radius as f64,
            0.0f32,
            std::f32::consts::TAU,
        ),
        crate::scene::model::wire_model::TangentGeom::PlanarCircle {
            center,
            axis_x,
            axis_y,
            radius,
        } => (
            center,
            axis_x,
            axis_y,
            radius,
            0.0f32,
            std::f32::consts::TAU,
        ),
        crate::scene::model::wire_model::TangentGeom::Arc {
            center,
            axis_x,
            axis_y,
            radius,
            start_angle,
            end_angle,
        } => (
            center,
            axis_x,
            axis_y,
            radius,
            start_angle as f32,
            end_angle as f32,
        ),
        _ => return None,
    };
    if radius <= 0.0
        || !radius.is_finite()
        || !start_angle.is_finite()
        || !end_angle.is_finite()
        || radius > ANALYTIC_MAX_RADIUS
    {
        return None;
    }

    let (ch, cl) = split_ds_xyz(center[0], center[1], center[2]);
    // Under half a pixel too, as in `emit_wire_packed` (#3470).
    let hw = wire.line_weight_px.max(0.0) * 0.5;
    let pat0 = [
        wire.pattern[0],
        wire.pattern[1],
        wire.pattern[2],
        wire.pattern[3],
    ];
    let pat1 = [
        wire.pattern[4],
        wire.pattern[5],
        wire.pattern[6],
        wire.pattern[7],
    ];

    let (start_width, end_width) = if !wire.taper_widths.is_empty() {
        if wire.taper_widths.len() >= 2 && wire.tangent_geoms.len() == 1 {
            (wire.taper_widths[0], *wire.taper_widths.last().unwrap())
        } else if wire.taper_widths.len() > geom_index {
            let sw = wire.taper_widths[geom_index];
            let ew = wire.taper_widths.get(geom_index + 1).copied().unwrap_or(sw);
            (sw, ew)
        } else {
            (wire.world_width, wire.world_width)
        }
    } else if wire.world_width > 0.0 {
        (wire.world_width, wire.world_width)
    } else {
        (0.0, 0.0)
    };

    let (color, bg_rule) = super::wire_gpu::bg_rule_of(wire, wire.color);
    Some(CircleInstance {
        center_high: ch,
        start_width,
        center_low: cl,
        radius: radius as f32,
        axis_x: [axis_x[0] as f32, axis_x[1] as f32, axis_x[2] as f32],
        start_angle,
        axis_y: [axis_y[0] as f32, axis_y[1] as f32, axis_y[2] as f32],
        end_angle,
        color,
        params: [hw, wire.pattern_length, draw_depth, end_width],
        pat0,
        pat1,
        extra: [bg_rule, 0.0, 0.0, 0.0],
    })
}

/// Helper to extract all analytical circle/arc instances from a `WireModel`.
///
/// Returns `Some(instances)` if the wire is non-empty, contains solely analytical
/// circle/arc tangent geometries, and has no mesh fills, text, or block instance.
pub fn extract_circle_instances(
    wire: &crate::scene::WireModel,
    draw_depth: f32,
) -> Option<Vec<CircleInstance>> {
    let mut instances = Vec::new();
    if extract_circle_instances_into(wire, draw_depth, &mut instances) {
        Some(instances)
    } else {
        None
    }
}

/// Allocation-free check whether this wire consists entirely of analytical circle/arc instances.
pub fn can_extract_circle_instances(wire: &crate::scene::WireModel) -> bool {
    // Patterned circular curves stay on the regular wire pipeline. Its dash
    // path is shared with LINE/POLYLINE and remains consistent across file
    // open/save cycles. The analytical circle path is reserved for continuous
    // curves until its linetype phase/LOD behaviour is fully equivalent.
    if wire.pattern_length > 0.0
        || wire.tangent_geoms.is_empty()
        || !wire.fill_tris.is_empty()
        || wire.fill_is_3d
        || !wire.text_verts.is_empty()
        || wire.render_instance.is_some()
    {
        return false;
    }
    // A thickness sweep adds the top curve and the connecting edges as
    // further runs; the analytical instance would draw the base alone. A
    // polyline drawn one run per segment (PLINEGEN off) has a run for each
    // arc and stays analytical: as strips, a wide arc whose half width
    // reaches its centre folds into a fan of rays (#4027).
    let breaks = wire.points.iter().filter(|point| point[0].is_nan()).count();
    if breaks > 0 && breaks + 1 != wire.tangent_geoms.len() {
        return false;
    }
    wire.tangent_geoms.iter().all(|geom| match *geom {
        crate::scene::model::wire_model::TangentGeom::Circle { radius, .. } => {
            radius > 0.0 && radius.is_finite() && radius as f64 <= ANALYTIC_MAX_RADIUS
        }
        crate::scene::model::wire_model::TangentGeom::PlanarCircle { radius, .. } => {
            radius > 0.0 && radius.is_finite() && radius <= ANALYTIC_MAX_RADIUS
        }
        crate::scene::model::wire_model::TangentGeom::Arc {
            radius,
            start_angle,
            end_angle,
            ..
        } => {
            radius > 0.0
                && radius.is_finite()
                && (start_angle as f32).is_finite()
                && (end_angle as f32).is_finite()
                && radius <= ANALYTIC_MAX_RADIUS
        }
        _ => false,
    })
}

/// Appends all analytical circle/arc instances from `wire` directly into `out`.
/// If extraction fails midway, `out` is restored to its original length and `false` is returned.
pub fn extract_circle_instances_into(
    wire: &crate::scene::WireModel,
    draw_depth: f32,
    out: &mut Vec<CircleInstance>,
) -> bool {
    if !can_extract_circle_instances(wire) {
        return false;
    }

    let initial_len = out.len();
    out.reserve(wire.tangent_geoms.len());
    for (i, geom) in wire.tangent_geoms.iter().enumerate() {
        if let Some(inst) = extract_circle_instance_from_geom_indexed(geom, wire, draw_depth, i) {
            out.push(inst);
        } else {
            out.truncate(initial_len);
            return false;
        }
    }
    true
}

/// Helper to extract a single analytical circle or circular arc instance from a `WireModel`.
pub fn extract_circle_instance(
    wire: &crate::scene::WireModel,
    draw_depth: f32,
) -> Option<CircleInstance> {
    if wire.tangent_geoms.len() == 1 {
        extract_circle_instances(wire, draw_depth).and_then(|mut v| v.pop())
    } else {
        None
    }
}

fn split_ds_xyz(x: f64, y: f64, z: f64) -> ([f32; 3], [f32; 3]) {
    let hx = x as f32;
    let lx = (x - hx as f64) as f32;
    let hy = y as f32;
    let ly = (y - hy as f64) as f32;
    let hz = z as f32;
    let lz = (z - hz as f64) as f32;
    ([hx, hy, hz], [lx, ly, lz])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn circle_instance_size_matches_stride() {
        assert_eq!(std::mem::size_of::<CircleInstance>(), 144);
    }

    #[test]
    fn extract_circle_instance_planar_success() {
        let mut wire = crate::scene::WireModel::default();
        wire.tangent_geoms
            .push(crate::scene::model::wire_model::TangentGeom::PlanarCircle {
                center: [100.0, 200.0, 300.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 1.0, 0.0],
                radius: 50.0,
            });
        wire.line_weight_px = 2.0;
        wire.color = [1.0, 0.0, 0.0, 1.0];

        let inst = extract_circle_instance(&wire, 1.5).expect("should extract planar circle");
        assert_eq!(inst.radius, 50.0);
        assert_eq!(inst.start_angle, 0.0);
        assert_eq!(inst.end_angle, std::f32::consts::TAU);
        assert_eq!(inst.center_high, [100.0, 200.0, 300.0]);
        assert_eq!(inst.color, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(inst.params[0], 1.0); // half lineweight
        assert_eq!(inst.params[2], 1.5); // draw depth
    }

    #[test]
    fn extract_circle_instance_arc_success() {
        let mut wire = crate::scene::WireModel::default();
        wire.tangent_geoms
            .push(crate::scene::model::wire_model::TangentGeom::Arc {
                center: [10.0, 20.0, 30.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 1.0, 0.0],
                radius: 25.0,
                start_angle: 0.5,
                end_angle: 2.5,
            });
        wire.line_weight_px = 3.0;
        wire.color = [0.0, 1.0, 0.0, 1.0];

        let inst = extract_circle_instance(&wire, 0.5).expect("should extract circular arc");
        assert_eq!(inst.radius, 25.0);
        assert_eq!(inst.start_angle, 0.5);
        assert_eq!(inst.end_angle, 2.5);
        assert_eq!(inst.center_high, [10.0, 20.0, 30.0]);
        assert_eq!(inst.color, [0.0, 1.0, 0.0, 1.0]);
        assert_eq!(inst.params[0], 1.5);
    }

    #[test]
    fn extract_circle_instance_rejects_non_planar_or_complex() {
        let mut wire = crate::scene::WireModel::default();
        wire.tangent_geoms
            .push(crate::scene::model::wire_model::TangentGeom::PlanarCircle {
                center: [0.0, 0.0, 0.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 1.0, 0.0],
                radius: 10.0,
            });
        // 1. With fill_tris (e.g. 3D solid or hatch)
        wire.fill_tris = vec![[0.0; 3]];
        assert!(extract_circle_instance(&wire, 0.0).is_none());

        // 2. Clear fill_tris, add render_instance (block instance)
        wire.fill_tris.clear();
        wire.render_instance = Some(Box::new(crate::scene::model::instance_model::RenderInstance {
            source_id: 1,
            translation: [0.0; 3],
        }));
        assert!(extract_circle_instance(&wire, 0.0).is_none());

        // 3. Invalid radius
        wire.render_instance = None;
        wire.tangent_geoms[0] = crate::scene::model::wire_model::TangentGeom::PlanarCircle {
            center: [0.0, 0.0, 0.0],
            axis_x: [1.0, 0.0, 0.0],
            axis_y: [0.0, 1.0, 0.0],
            radius: -5.0,
        };
        assert!(extract_circle_instance(&wire, 0.0).is_none());
    }

    #[test]
    fn extract_circle_instance_constant_wide_arc() {
        let mut wire = crate::scene::WireModel::default();
        wire.tangent_geoms
            .push(crate::scene::model::wire_model::TangentGeom::Arc {
                center: [100.0, 50.0, 0.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 1.0, 0.0],
                radius: 40.0,
                start_angle: 0.0,
                end_angle: std::f64::consts::PI,
            });
        wire.world_width = 12.0;
        wire.color = [1.0, 0.5, 0.0, 1.0];

        let inst = extract_circle_instance(&wire, 0.0).expect("extract constant wide arc");
        assert_eq!(inst.start_width, 12.0);
        assert_eq!(inst.params[3], 12.0); // end_width
        assert_eq!(inst.radius, 40.0);
    }

    #[test]
    fn extract_circle_instance_tapered_arc() {
        let mut wire = crate::scene::WireModel::default();
        wire.tangent_geoms
            .push(crate::scene::model::wire_model::TangentGeom::Arc {
                center: [0.0, 0.0, 0.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 1.0, 0.0],
                radius: 30.0,
                start_angle: 0.2,
                end_angle: 1.8,
            });
        wire.world_width = 20.0;
        wire.taper_widths = vec![4.0, 20.0];
        wire.color = [0.2, 0.8, 1.0, 1.0];

        let inst = extract_circle_instance(&wire, 0.0).expect("extract tapered arc");
        assert_eq!(inst.start_width, 4.0);
        assert_eq!(inst.params[3], 20.0); // end_width
        assert_eq!(inst.radius, 30.0);
    }

    #[test]
    fn extract_circle_instance_accepts_pick_tris() {
        let mut wire = crate::scene::WireModel::default();
        wire.tangent_geoms
            .push(crate::scene::model::wire_model::TangentGeom::Circle {
                center: [5.0, 5.0, 0.0],
                radius: 15.0,
            });
        wire.world_width = 6.0;
        wire.pick_tris = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        wire.pick_tris_low = vec![[0.0; 3]; 3];

        let insts =
            extract_circle_instances(&wire, 0.0).expect("wide curve with pick_tris should extract");
        assert_eq!(insts.len(), 1);
        assert_eq!(insts[0].start_width, 6.0);
        assert_eq!(insts[0].params[3], 6.0);
    }

}
