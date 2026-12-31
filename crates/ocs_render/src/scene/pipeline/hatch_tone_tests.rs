//! A pattern hatch whose lines come closer than 1.25 px on screen keeps
//! every 2nd, 4th, 8th... line, 1.25 to 2.5 px apart, in both the
//! storage-buffer and the texture-packed hatch shaders: it stays dense but
//! reads as lines, never as a solid block.
use super::*;
use crate::scene::model::hatch_model::{HatchPattern, PatFamily};
use crate::scene::view::camera::Camera;
use iced::futures::executor::block_on;

const SIZE: u32 = 256;

/// A 100 x 100 square hatched with horizontal lines `spacing` apart.
pub(super) fn lines_hatch(spacing: f32) -> HatchModel {
    HatchModel {
        entity: None,
        effective_layer: None,
        pattern_origin: None,
        render_instance: None,
        world_origin: [0.0, 0.0],
        boundary: std::sync::Arc::new(vec![[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]]),
        boundary_wcs: None,
        fill_plane: None,
        fill_plane_boundary: None,
        boundary_exterior: None,
        boundary_sources: None,
        boundary_paths: None,
        style: document::entities::HatchStyleType::Normal,
        pattern: HatchPattern::Pattern(vec![PatFamily {
            angle_deg: 0.0,
            x0: 0.0,
            y0: 0.0,
            dx: 0.0,
            dy: spacing,
            dashes: Vec::new(),
        }]),
        name: "LINES".into(),
        color: [1.0, 1.0, 1.0, 1.0],
        aci: 7,
        line_weight_px: 1.0,
        angle_offset: 0.0,
        scale: 1.0,
        draw_depth: 0.0,
    }
}

/// Share of the pixels in the middle of the square that the hatch lights,
/// with the square filling the frame.
fn lit_share(device: &wgpu::Device, queue: &wgpu::Queue, hatch: HatchModel) -> f32 {
    lit_share_in_style(device, queue, hatch, |_| {})
}

/// Share of the middle of the frame left wholly clear (under 10 % lit).
fn clear_share(device: &wgpu::Device, queue: &wgpu::Queue, hatch: HatchModel) -> f32 {
    frame_shares(device, queue, hatch, |_| {}).1
}

/// How far the lit share of 8 x 8 blocks of the middle of the frame spreads
/// (most lit block less least lit): stripes beating against the pixel grid
/// spread it wide, an even texture keeps it small.
fn block_spread(device: &wgpu::Device, queue: &wgpu::Queue, hatch: HatchModel) -> f32 {
    frame_shares(device, queue, hatch, |_| {}).2
}

/// [`lit_share`] with the frame uniforms changed by `style` first, as a
/// viewport's visual style changes them.
pub(super) fn lit_share_in_style(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    hatch: HatchModel,
    style: impl FnOnce(&mut Uniforms),
) -> f32 {
    frame_shares(device, queue, hatch, style).0
}

/// The side of the frame [`draw_frame`] draws, in pixels.
pub(super) const FRAME_SIZE: u32 = SIZE;

/// The camera [`draw_frame`] looks through, at the square (0, 0)-(100, 100).
pub(super) fn frame_camera() -> Camera {
    let mut camera = Camera::default();
    camera.fit_to_bounds(
        glam::Vec3::new(0.0, 0.0, 0.0),
        glam::Vec3::new(100.0, 100.0, 0.0),
        1.0,
    );
    camera
}

/// The hatch drawn on black, as rows of RGBA pixels from the top.
pub(super) fn draw_frame(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    hatch: HatchModel,
    style: impl FnOnce(&mut Uniforms),
) -> Vec<u8> {
    let mut pipeline = Pipeline::new(device, queue, wgpu::TextureFormat::Rgba8Unorm);
    let bounds = Rectangle::with_size(Size::new(SIZE as f32, SIZE as f32));
    let camera = frame_camera();
    let mut uniforms = Uniforms::new(&camera, bounds, false);
    style(&mut uniforms);
    pipeline.ensure_depth_texture(device, Size::new(SIZE, SIZE));
    pipeline.upload_uniforms(device, queue, &uniforms);
    pipeline.upload_hatches(device, queue, &[hatch]);
    pipeline.compute_hatch_lod(
        queue,
        camera.view_proj_rte(bounds),
        camera.eye(),
        SIZE,
        SIZE,
    );
    let size = wgpu::Extent3d {
        width: SIZE,
        height: SIZE,
        depth_or_array_layers: 1,
    };
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("hatch tone"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("hatch tone readback"),
        size: (SIZE * SIZE * 4) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    let rect = Rectangle {
        x: 0,
        y: 0,
        width: SIZE,
        height: SIZE,
    };
    pipeline.render(
        &mut encoder,
        &view,
        RenderPlace { raster: bounds, surface_dest: rect, surface_clip: rect },
        [0., 0., 0., 1.],
        SolidStyle::default(),
    );
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &target,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(SIZE * 4),
                rows_per_image: Some(SIZE),
            },
        },
        size,
    );
    queue.submit([encoder.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    readback.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        tx.send(r).unwrap();
    });
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    rx.recv().unwrap().unwrap();
    let bytes = readback.slice(..).get_mapped_range().to_vec();
    readback.unmap();
    bytes
}

/// The lit and the clear share of the middle of the frame, and the spread
/// of the lit share over its 8 x 8 blocks.
fn frame_shares(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    hatch: HatchModel,
    style: impl FnOnce(&mut Uniforms),
) -> (f32, f32, f32) {
    let bytes = draw_frame(device, queue, hatch, style);
    // The middle half of the frame lies well inside the square.
    let (from, to) = (SIZE as usize / 4, SIZE as usize * 3 / 4);
    let (mut lit, mut clear) = (0usize, 0usize);
    const BLOCK: usize = 8;
    let per_side = (to - from) / BLOCK;
    let mut block_lit = vec![0usize; per_side * per_side];
    for y in from..to {
        for x in from..to {
            let value = bytes[(y * SIZE as usize + x) * 4];
            if value > 127 {
                lit += 1;
                block_lit[(y - from) / BLOCK * per_side + (x - from) / BLOCK] += 1;
            }
            if value < 26 {
                clear += 1;
            }
        }
    }
    let area = ((to - from) * (to - from)) as f32;
    let shares = block_lit.iter().map(|&n| n as f32 / (BLOCK * BLOCK) as f32);
    let (low, high) = shares.fold((1.0f32, 0.0f32), |(lo, hi), v| (lo.min(v), hi.max(v)));
    (lit as f32 / area, clear as f32 / area, high - low)
}

#[test]
#[ignore = "requires a GPU adapter"]
fn crowded_pattern_lines_thin_out_instead_of_filling() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&Default::default())).expect("GPU adapter");
    for packed in [false, true] {
        let mut limits = adapter.limits();
        if packed {
            limits.max_storage_buffers_per_shader_stage = 0;
        }
        let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: limits,
            ..Default::default()
        }))
        .expect("GPU device");
        let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
        // About 0.43 world units a pixel: lines 3 units apart are 7 px apart
        // and drawn as lines; 0.6 units apart they are 1.4 px apart.
        // 0.15 units apart they are 0.35 px apart and one in four is kept,
        // 1.4 px apart again.
        let sparse = lit_share(&device, &queue, lines_hatch(3.0));
        let dense = lit_share(&device, &queue, lines_hatch(0.6));
        let crowded = lit_share(&device, &queue, lines_hatch(0.15));
        assert!(
            sparse > 0.05 && sparse < 0.3,
            "lines 7 px apart light {sparse} of the area, packed={packed}"
        );
        assert!(
            dense > 0.45 && dense < 0.9,
            "1-px lines 1.4 px apart, all kept, light {dense} of the area, packed={packed}"
        );
        assert!(
            crowded > 0.45 && crowded < 0.9,
            "1-px lines 0.35 px apart, every 4th kept, light {crowded} of the area, packed={packed}"
        );
        // Lines under 3 px apart have hard edges and leave clean gaps, so
        // what lies under the hatch shows between them.
        let gaps = clear_share(&device, &queue, lines_hatch(0.6));
        assert!(
            gaps > 0.15,
            "1-px lines 1.4 px apart leave {gaps} of the area clear, packed={packed}"
        );
        // At 45° they light one pixel a row, an even texture: a band one
        // pixel wide across the line lit one or two a row and beat into
        // thick stripes.
        let mut slanted = lines_hatch(0.65);
        if let HatchPattern::Pattern(families) = &mut slanted.pattern {
            families[0].angle_deg = 45.0;
        }
        let spread = block_spread(&device, &queue, slanted);
        eprintln!("45° lines 1.5 px apart: block spread {spread}, packed={packed}");
        assert!(
            spread < 0.08,
            "45° lines 1.5 px apart spread {spread} over 8 x 8 blocks, packed={packed}"
        );
        assert!(
            block_on(validation.pop()).is_none(),
            "GPU validation failed"
        );
    }
}
