use super::blit_pipelines::{blit_layouts, BlitPipelines};
use super::fill_pipelines::*;
use super::line_pipelines::*;
use super::mesh_pipelines::*;
use super::*;

/// What the pipelines of the drawing's passes are made with.
pub(super) struct PipelineSetup<'a> {
    pub(super) device: &'a wgpu::Device,
    pub(super) format: wgpu::TextureFormat,
    pub(super) frame_bgl: &'a wgpu::BindGroupLayout,
    pub(super) content_stencil: &'a wgpu::StencilState,
}

/// Bind group layout 0 — shared by wire and hatch pipelines.
fn frame_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    crate::scene::pipeline::shared_bind_group_layout(device, &wgpu::BindGroupLayoutDescriptor {
        label: Some("viewer.frame_bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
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
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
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
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 5,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Depth,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 6,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                count: None,
            },
            // The depth of the filled meshes, which hides 2D behind them
            // (`behind_meshes` in draw_order.wgsl). Bound as unfilterable
            // float: the GLSL backend cannot `textureLoad` a depth texture.
            wgpu::BindGroupLayoutEntry {
                binding: 7,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            // How much of the draw order this viewport keeps
            // (`draw_order_share` in draw_order.wgsl).
            wgpu::BindGroupLayoutEntry {
                binding: 8,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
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

fn shadow_frame_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    crate::scene::pipeline::shared_bind_group_layout(device, &wgpu::BindGroupLayoutDescriptor {
        label: Some("shadow.frame_bgl"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    })
}

/// One pixel of a colour, until a drawing brings its own texture.
fn placeholder_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &'static str,
    rgba: [u8; 4],
) -> wgpu::Texture {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        texture.as_image_copy(),
        &rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4),
            rows_per_image: Some(1),
        },
        wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    texture
}

impl Pipeline {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        // ── Shared frame uniform buffer (view_proj etc.) ───────────────────
        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("viewer.uniform_buffer"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let selection_uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("viewer.selection_uniform_buffer"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let frame_bgl = frame_layout(device);
        let shadow_frame_bgl = shadow_frame_layout(device);

        let background_texture = placeholder_texture(device, queue, "background.placeholder", [0, 0, 0, 255]);
        let environment_texture =
            placeholder_texture(device, queue, "environment.placeholder", [128, 128, 128, 255]);
        let background_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("background.sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let shadow_fallback_texture = create_shadow_texture(device, 1);
        let shadow_fallback_view =
            shadow_fallback_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let shadow_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shadow.sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            compare: Some(wgpu::CompareFunction::LessEqual),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let background_view =
            background_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let environment_view =
            environment_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let draw_order_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("viewer.draw_order_share"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(
            &draw_order_buffer,
            0,
            bytemuck::cast_slice(&[1.0_f32, 0.0, 0.0, 0.0]),
        );
        let mesh_depth_texture = create_mesh_depth_texture(device, Size::new(1, 1), false);
        let mesh_depth_view =
            mesh_depth_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut frame_views = FrameViews {
            background: &background_view,
            environment: &environment_view,
            background_sampler: &background_sampler,
            shadow: &shadow_fallback_view,
            shadow_sampler: &shadow_sampler,
            mesh_depth: &mesh_depth_view,
            draw_order: &draw_order_buffer,
        };
        let uniform_bind_group =
            frame_bind_group(device, &frame_bgl, &uniform_buffer, &frame_views);
        let selection_uniform_bind_group =
            frame_bind_group(device, &frame_bgl, &selection_uniform_buffer, &frame_views);
        frame_views.mesh_depth = &shadow_fallback_view;
        let mesh_depth_bind_group =
            frame_bind_group(device, &frame_bgl, &uniform_buffer, &frame_views);
        let shadow_uniform_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shadow.frame_bind_group"),
            layout: &shadow_frame_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        // ── Wire pipeline ──────────────────────────────────────────────────
        // Select the renderer tier from device limits.
        let device_caps = DeviceCapabilities::detect(device);
        #[cfg(not(target_arch = "wasm32"))]
        let force_compat_renderer = crate::config::gui_config().compat_renderer;
        #[cfg(target_arch = "wasm32")]
        let force_compat_renderer = false;
        let wire_mode = wire_gpu::WirePipelineMode::select(device_caps, force_compat_renderer);
        let wire_const_bgl = wire_mode
            .uses_storage()
            .then(|| wire_gpu::WireConst::bind_group_layout(device));
        let mut wire_bgls: Vec<Option<&wgpu::BindGroupLayout>> = vec![Some(&frame_bgl)];
        if let Some(bgl) = &wire_const_bgl {
            wire_bgls.push(Some(bgl));
        }
        let wire_layout = crate::scene::pipeline::shared_pipeline_layout(device, &wgpu::PipelineLayoutDescriptor {
            label: Some("wire.pipeline_layout"),
            bind_group_layouts: &wire_bgls,
            immediate_size: 0,
        });
        let block_wire_const_bgl =
            wire_gpu::block_const_bind_group_layout(device, wire_mode.uses_storage());
        let block_wire_layout = crate::scene::pipeline::shared_pipeline_layout(device, &wgpu::PipelineLayoutDescriptor {
            label: Some("block_wire.pipeline_layout"),
            bind_group_layouts: &[Some(&frame_bgl), Some(&block_wire_const_bgl)],
            immediate_size: 0,
        });

        let depth_tex = create_depth_texture(device, Size::new(1, 1));
        let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());

        // Stencil test shared by every paper content pipeline: draw only where
        // the stencil equals the bound reference. Non-clipped content binds
        // reference 0 (matching the frame's stencil, cleared to 0); a clip
        // region's content binds reference 1 after its boundary has been stamped
        // into the stencil by the clip-mask pipeline. In Model space nothing
        // masks the stencil, so it stays 0 and reference 0 always passes.
        let content_stencil_face = wgpu::StencilFaceState {
            compare: wgpu::CompareFunction::Equal,
            fail_op: wgpu::StencilOperation::Keep,
            depth_fail_op: wgpu::StencilOperation::Keep,
            pass_op: wgpu::StencilOperation::Keep,
        };
        let content_stencil = wgpu::StencilState {
            front: content_stencil_face,
            back: content_stencil_face,
            read_mask: 0xff,
            write_mask: 0x00,
        };
        let setup = PipelineSetup {
            device,
            format,
            frame_bgl: &frame_bgl,
            content_stencil: &content_stencil,
        };

        let background_pipeline = background_pipeline(&setup);
        let wire_pipelines = WirePipelines::new(&setup, wire_mode, &wire_layout);
        let point_glyph_bgl = super::point_gpu::PointPass::glyph_bind_group_layout(device);
        let point_pipelines = PointPipelines::new(&setup, &point_glyph_bgl);
        let clip_mask_pipeline = clip_mask_pipeline(device, format);
        let block_wire_pipelines = BlockWirePipelines::new(&setup, wire_mode, &block_wire_layout);
        let (wipeout_bgl1, wipeout_pipeline) = wipeout_pipeline(&setup);

        // ── Hatch renderer ─────────────────────────────────────────────────
        // The façade owns capability selection plus both backend lifecycles.
        let hatch_gpu = hatch_gpu::HatchGpu::new(
            device,
            format,
            &frame_bgl,
            &content_stencil,
            device_caps,
            force_compat_renderer,
        );
        let hatch_translucent_gpu = hatch_gpu::HatchGpu::new(
            device,
            format,
            &frame_bgl,
            &content_stencil,
            device_caps,
            force_compat_renderer,
        );
        #[cfg(not(target_arch = "wasm32"))]
        if std::env::var_os("RUST_LOG").is_some() {
            eprintln!(
                "renderer pipelines: wire={} hatch={} mesh=vertex (storage buffers/stage: {})",
                if wire_mode.uses_storage() {
                    "storage"
                } else {
                    "packed"
                },
                hatch_gpu.backend_name(),
                device.limits().max_storage_buffers_per_shader_stage
            );
        }
        #[cfg(target_arch = "wasm32")]
        log::info!(
            "renderer pipelines: wire={} hatch={} mesh={} (storage buffers/stage: {})",
            if wire_mode.uses_storage() {
                "storage"
            } else {
                "packed"
            },
            hatch_gpu.backend_name(),
            "vertex",
            device.limits().max_storage_buffers_per_shader_stage
        );

        // ── Mesh pipeline ──────────────────────────────────────────────────
        let mesh_material_bgl = mesh_material_layout(device);
        let (mesh_default_material_bind_group, mesh_default_material_memory) =
            mesh_gpu::create_material_bind_group(device, queue, &mesh_material_bgl, None);

        let shadow_pipelines = ShadowPipelines::new(device, &shadow_frame_bgl, &mesh_material_bgl);
        let mesh_pipelines = MeshPipelines::new(&setup, &mesh_material_bgl);
        let face_pipelines = Face3DPipelines::new(&setup);

        let (image_bgl1, image_pipeline) = image_pipeline(&setup);
        let live_map_pipeline =
            live_map_gpu::LiveMapPipeline::new(device, format, content_stencil.clone(), msaa_samples());

        let (point_cloud_pipeline, gpu_point_clouds) = point_cloud_pipeline(&setup);

        // ── Text (SDF glyph quads) ─────────────────────────────────────────
        let text_atlas_bgl = text_gpu::TextAtlasGpu::bind_group_layout(device);
        let text_pipelines = text_gpu::create_pipelines(
            device,
            &frame_bgl,
            &text_atlas_bgl,
            format,
            msaa_samples(),
            &content_stencil,
        );

        let text_preview_overlay_pipeline =
            text_gpu::create_overlay_pipeline(device, &frame_bgl, &text_atlas_bgl, format);
        let circle_preview_overlay_pipeline =
            circle_gpu::create_overlay_pipeline(device, &frame_bgl, format);
        let ellipse_preview_overlay_pipeline =
            ellipse_gpu::create_overlay_pipeline(device, &frame_bgl, format);

        let circle_pipelines = circle_gpu::create_pipelines(
            device,
            &frame_bgl,
            format,
            msaa_samples(),
            &content_stencil,
        );

        let ellipse_pipelines = ellipse_gpu::create_pipelines(
            device,
            &frame_bgl,
            format,
            msaa_samples(),
            &content_stencil,
        );

        let viewcube = ViewCubePipeline::new(device, queue, format);

        let init_size = Size::new(1, 1);
        let resolve_tex = create_resolve_texture(device, init_size, format);
        let resolve_view = resolve_tex.create_view(&wgpu::TextureViewDescriptor::default());
        // At 1 sample there is nothing to resolve: draw into the resolve texture.
        let msaa_view = if msaa_samples() > 1 {
            create_msaa_texture(device, init_size, format)
                .create_view(&wgpu::TextureViewDescriptor::default())
        } else {
            resolve_tex.create_view(&wgpu::TextureViewDescriptor::default())
        };

        // ── Blit pipeline (resolve texture → surface target) ──────────────
        let (blit_bgl, glow_bgl) = blit_layouts(device);

        // UV crop uniform: [uv_offset_x, uv_offset_y, uv_scale_x, uv_scale_y]
        // padded to 16 bytes (std140 vec2 alignment). Defaulted to the
        // identity crop (offset 0, scale 1) for the common on-canvas case.
        let blit_uniform_buffer = gpu_upload::upload_buffer(
            device,
            queue,
            "blit.uniform_buffer",
            &[0.0f32, 0.0, 1.0, 1.0, 0.85, 8.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        );

        let blit_pipelines = BlitPipelines::new(device, format, &blit_bgl, &glow_bgl);

        let blit_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("blit.sampler"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        // Bound with the halo; the composite reads it pixel for pixel.
        let halo_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("halo.sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let blit_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("blit.bind_group"),
            layout: &blit_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&resolve_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&blit_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: blit_uniform_buffer.as_entire_binding(),
                },
            ],
        });

        Self {
            background_pipeline,
            shadow_pipelines,
            wire_pipelines,
            point_glyph_bgl,
            point_pipelines,
            points: Default::default(),
            block_wire_pipelines,
            clip_mask_pipeline,
            circle_preview_overlay_pipeline,
            ellipse_preview_overlay_pipeline,
            text_preview_overlay_pipeline,
            preview_overlay_direct: false,
            circle_pipelines,
            ellipse_pipelines,
            wire_const_bgl,
            block_wire_const_bgl,
            block_wire_mode: wire_mode,
            gpu_error_epoch: gpu_errors_seen(),
            wipeout_pipeline,
            hatch_gpu,
            hatch_translucent_gpu,
            image_pipeline,
            live_map_pipeline,
            point_cloud_pipeline,
            text_pipelines,
            text_atlas_bgl,
            text_atlas_gpu: None,
            text_atlas_revision: 0,
            text_gpu: Vec::new(),
            block_text_gpu: Vec::new(),
            block_text_highlight_gpu: Vec::new(),
            text_highlight_gpu: Vec::new(),
            text_preview_gpu: Vec::new(),
            hatch_lod_view: None,
            silhouette_chunks: Vec::new(),
            silhouette_source_key: (usize::MAX, usize::MAX, u64::MAX),
            silhouette_source_groups: Default::default(),
            silhouette_detail: Default::default(),
            silhouettes_slow: false,
            silhouette_job: None,
            silhouettes_left: Default::default(),
            mesh_pipelines,
            mesh_material_bgl,
            mesh_default_material_bind_group,
            mesh_default_material_memory,
            face_pipelines,
            uniform_buffer,
            frame_bgl,
            uniform_bind_group,
            selection_uniform_buffer,
            selection_uniform_bind_group,
            shadow_uniform_bind_group,
            mesh_depth_bind_group,
            draw_order_buffer,
            mesh_depth_texture,
            mesh_depth_view,
            meshes_hide_2d: true,
            transparency_shown: false,
            mesh_depth_copy: false,
            background_texture,
            environment_texture,
            background_sampler,
            background_source_id: 0,
            environment_source_id: 0,
            shadow_full: None,
            _shadow_fallback_texture: shadow_fallback_texture,
            shadow_fallback_view,
            shadow_sampler,
            shadow_enabled: false,
            wipeout_bgl1,
            image_bgl1,
            depth_texture_size: Size::new(1, 1),
            viewport: None,
            // (0, 0) forces the first `ensure_depth_texture` to allocate at the
            // real rounded size — the constructor textures above are placeholders.
            alloc_size: Size::new(0, 0),
            targets_released: false,
            depth_view,
            msaa_view,
            resolve_view,
            wire_highlight_target: None,
            wire_highlight_solids: None,
            wire_highlight_dirty: false,
            blit_pipelines,
            halo_glow: std::sync::atomic::AtomicBool::new(true),
            blit_bind_group_layout: blit_bgl,
            glow_bind_group_layout: glow_bgl,
            blit_sampler,
            halo_sampler,
            blit_bind_group,
            blit_uniform_buffer,
            surface_format: format,
            gpu_wires: std::sync::Arc::new(vec![]),
            gpu_circles: std::sync::Arc::new(vec![]),
            gpu_ellipses: std::sync::Arc::new(vec![]),
            gpu_block_wires: std::sync::Arc::new(vec![]),
            block_lod: Default::default(),
            wire_arena: None,
            wire_arena_mesh: None,
            wire_arena_fallback: std::sync::Arc::new(Vec::new()),
            wire_arena_fallback_kind: None,
            wire_arena_fallback_handles: rustc_hash::FxHashSet::default(),
            wire_arena_id: u64::MAX,
            wire_borrowed: false,
            wire_arena_depth_generation: u64::MAX,
            wire_arena_adopted: false,
            dense_highlight_consts: Vec::new(),
            partition_contributors: wire_arena::ContributorSet::default(),
            analytic_slots: None,
            partition_depth_generation: u64::MAX,
            wire_cull_key: (u64::MAX, u64::MAX, 0, 0),
            wire_cull_view: None,
            hatch_lod_key: (usize::MAX, u64::MAX, 0, 0, false),
            wipeout_lod_key: (usize::MAX, u64::MAX, 0, 0, false),
            silhouette_key: super::NO_SILHOUETTE_KEY,
            clip_boundary: None,
            gpu_selected_wires: vec![],
            selected_highlight_gpu_cache: None,
            highlight_wire_cache: rustc_hash::FxHashMap::default(),
            highlight_wire_cache_key: None,
            highlight_wire_cache_bytes: 0,
            highlight_wire_chunks: rustc_hash::FxHashMap::default(),
            highlight_wire_chunk_bytes: 0,
            gpu_selected_circles: vec![],
            gpu_selected_ellipses: vec![],
            gpu_selected_block_wires: vec![],
            solid_edges: Default::default(),
            gpu_preview_wires: vec![],
            gpu_preview_block_wires: vec![],
            gpu_preview_circles: vec![],
            gpu_preview_ellipses: vec![],
            gpu_halo_wires: vec![],
            gpu_halo_circles: vec![],
            gpu_halo_ellipses: vec![],
            cached_halo_source: None,
            gpu_overlay_wires: vec![],
            gpu_overlay_late: vec![],
            plan_preview: None,
            drawing_plan: false,
            gpu_overlay_block_wires: vec![],
            overlay_blocks: Default::default(),
            block_view: None,
            gpu_overlay_circles: vec![],
            gpu_overlay_ellipses: vec![],
            overlay_shared: Vec::new(),
            overlay_analytical: false,
            overlay_id: u64::MAX,
            analytic_key: u64::MAX,
            analytic_own: false,
            overlay_text_gpu: Vec::new(),
            overlay_block_text_gpu: Vec::new(),
            gpu_wipeouts: Default::default(),
            wipeout_skip_flags: vec![],
            gpu_images: vec![],
            gpu_live_map: Default::default(),
            gpu_point_clouds,
            gpu_mesh_batch: Default::default(),
            gpu_mesh_dynamic: vec![],
            mesh_disabled_chunks: rustc_hash::FxHashSet::default(),
            mesh_dynamic_handles: rustc_hash::FxHashSet::default(),
            cached_mesh_content_id: u64::MAX,
            mesh_orders: Default::default(),
            mesh_order_source: None,
            mesh_ranges_by_handle: rustc_hash::FxHashMap::default(),
            mesh_lod_view: None,
            mesh_lod_levels: rustc_hash::FxHashMap::default(),
            mesh_lod_draws: rustc_hash::FxHashMap::default(),
            mesh_hidden_chunks: Default::default(),
            mesh_highlight_draws: vec![],
            mesh_highlight_handles: Default::default(),
            cached_highlight_key: (u64::MAX, u64::MAX),
            cached_mesh_hover_generation: None,
            gpu_face3d_fill: None,
            gpu_face3d_edges: vec![],
            see_through: Default::default(),
            viewcube,
            cached_hatch_source: None,
            cached_preview_hatch_source: None,
            cached_selection_hatch_source: None,
            cached_wipeout_source: None,
            cached_image_source: None,
            cached_point_cloud_source: None,
            cached_text_source: None,
            cached_block_text_key: (0, 0),
            cached_annotation_highlight_source: None,
            cached_selected_annotation_source: None,
            cached_selected_extra: None,
            cached_mesh_source: None,
            cached_face3d_source: None,
            cached_face3d_depth_source: None,
            cached_fill_mode: false,
            cached_epoch: (u64::MAX, u64::MAX, u64::MAX),
            cached_wire_id: u64::MAX,
            cached_arena_id: u64::MAX,
            cached_selection: (u64::MAX, u64::MAX),
            cached_hover_generation: None,
            hover_text_gpu_cache: None,
            cached_face3d_key: (u64::MAX, false, false, u64::MAX),
            faces_among_wires: (u64::MAX, false),
            cached_solid_visibility: (u64::MAX, [u32::MAX; 3], u64::MAX),
            wire_handle_index: std::sync::Arc::new(rustc_hash::FxHashMap::default()),
            render_sig: u64::MAX,
            render_origin: [u32::MAX; 2],
            skip_geometry: false,
            skip_hatch_frame: false,
            skip_background: false,
            points_alone: false,
            occluded_edges: false,
            slot_id: u64::MAX,
            slot_owner: std::sync::Weak::new(),
        }
    }

    /// Upload block placements while reusing unchanged geometry.
    pub fn upload_block_wires(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[wire_gpu::BlockRef<'_>],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        block_geometry: &mut wire_gpu::BlockGeometryCache,
    ) -> Vec<BlockWireGpu> {
        BlockWireGpu::from_wires(
            device,
            queue,
            wires,
            depth_map,
            None,
            wire_gpu::BlockWireTarget {
                const_bgl: &self.block_wire_const_bgl,
                mode: self.block_wire_mode,
            },
            Some(block_geometry),
        )
    }

    /// Upload GPU-instanced analytical circles from a wire slice.
    pub fn upload_circles(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[WireModel],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
    ) -> Vec<CircleGpu> {
        let mut instances: Vec<CircleInstance> = Vec::new();
        let mut unused_ellipses = Vec::new();
        for wire in wires {
            if !wire.display_visible {
                continue;
            }
            let depth = wire_gpu::wire_draw_depth(wire, depth_map);
            wire_gpu::push_stub_analytical_instances(wire, depth_map, &mut instances, &mut unused_ellipses);
            unused_ellipses.clear();
            if let Some(insts) = circle_gpu::extract_circle_instances(wire, depth) {
                instances.extend(insts);
            }
        }
        self.upload_circles_from_instances(device, queue, &instances)
    }

    /// Upload GPU-instanced analytical circles from pre-extracted instances.
    pub fn upload_circles_from_instances(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        instances: &[CircleInstance],
    ) -> Vec<CircleGpu> {
        if instances.is_empty() {
            vec![]
        } else {
            let mut sorted = instances.to_vec();
            {
                // A stable parallel sort: the same order, a quarter-million
                // instances sorted across the cores.
                #[cfg(not(target_arch = "wasm32"))]
                use rayon::prelude::*;
                #[cfg(not(target_arch = "wasm32"))]
                sorted.par_sort_by(|a, b| a.params[2].total_cmp(&b.params[2]));
                #[cfg(target_arch = "wasm32")]
                sorted.sort_by(|a, b| a.params[2].total_cmp(&b.params[2]));
            }
            vec![CircleGpu::from_instances(
                device,
                queue,
                "viewer.circles",
                &sorted,
            )]
        }
    }

    /// Upload GPU-instanced analytical ellipses from a wire slice.
    pub fn upload_ellipses(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[WireModel],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
    ) -> Vec<EllipseGpu> {
        let mut instances: Vec<EllipseInstance> = Vec::new();
        let mut unused_circles = Vec::new();
        for wire in wires {
            if !wire.display_visible {
                continue;
            }
            let depth = wire_gpu::wire_draw_depth(wire, depth_map);
            wire_gpu::push_stub_analytical_instances(wire, depth_map, &mut unused_circles, &mut instances);
            unused_circles.clear();
            if let Some(insts) = ellipse_gpu::extract_ellipse_instances(wire, depth) {
                instances.extend(insts);
            }
        }
        self.upload_ellipses_from_instances(device, queue, &instances)
    }

    /// Upload GPU-instanced analytical ellipses from pre-extracted instances.
    pub fn upload_ellipses_from_instances(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        instances: &[EllipseInstance],
    ) -> Vec<EllipseGpu> {
        if instances.is_empty() {
            vec![]
        } else {
            let mut sorted = instances.to_vec();
            {
                #[cfg(not(target_arch = "wasm32"))]
                use rayon::prelude::*;
                #[cfg(not(target_arch = "wasm32"))]
                sorted.par_sort_by(|a, b| a.params[2].total_cmp(&b.params[2]));
                #[cfg(target_arch = "wasm32")]
                sorted.sort_by(|a, b| a.params[2].total_cmp(&b.params[2]));
            }
            vec![EllipseGpu::from_instances(
                device,
                queue,
                "viewer.ellipses",
                &sorted,
            )]
        }
    }

    /// `upload_block_wires`, also reporting where every placement landed.
    pub fn upload_block_wires_tracked(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[wire_gpu::BlockRef<'_>],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        block_geometry: &mut wire_gpu::BlockGeometryCache,
    ) -> (Vec<BlockWireGpu>, Option<wire_gpu::BlockTracking>) {
        BlockWireGpu::from_wires_tracked(
            device,
            queue,
            wires,
            depth_map,
            wire_gpu::BlockWireTarget {
                const_bgl: &self.block_wire_const_bgl,
                mode: self.block_wire_mode,
            },
            Some(block_geometry),
        )
    }

    /// `upload_circles_from_instances`, also reporting where each instance
    /// landed in the depth-sorted buffer, paired with the reference that owns it.
    pub fn upload_circles_tracked(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        instances: &[CircleInstance],
        owners: &[document::Handle],
    ) -> (
        Vec<CircleGpu>,
        Vec<(document::Handle, analytic_slots::CurveSlot)>,
    ) {
        if instances.is_empty() {
            return (Vec::new(), Vec::new());
        }
        let (sorted, position) = analytic_slots::sort_by_depth(instances, |c| c.params[2]);
        let gpu = CircleGpu::from_instances(device, queue, "viewer.circles", &sorted);
        let slots = owners
            .iter()
            .zip(position)
            .enumerate()
            .map(|(original, (owner, index))| {
                (
                    *owner,
                    analytic_slots::CurveSlot {
                        index,
                        depth_bits: instances[original].params[2].to_bits(),
                    },
                )
            })
            .collect();
        (vec![gpu], slots)
    }

    /// The ellipse counterpart of `upload_circles_tracked`.
    pub fn upload_ellipses_tracked(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        instances: &[EllipseInstance],
        owners: &[document::Handle],
    ) -> (
        Vec<EllipseGpu>,
        Vec<(document::Handle, analytic_slots::CurveSlot)>,
    ) {
        if instances.is_empty() {
            return (Vec::new(), Vec::new());
        }
        let (sorted, position) = analytic_slots::sort_by_depth(instances, |e| e.params[2]);
        let gpu = EllipseGpu::from_instances(device, queue, "viewer.ellipses", &sorted);
        let slots = owners
            .iter()
            .zip(position)
            .enumerate()
            .map(|(original, (owner, index))| {
                (
                    *owner,
                    analytic_slots::CurveSlot {
                        index,
                        depth_bits: instances[original].params[2].to_bits(),
                    },
                )
            })
            .collect();
        (vec![gpu], slots)
    }
}

