//! The selection halo reaches as far as the halo width set in Options.

use super::*;
use crate::scene::model::wire_model::WireModel;
use crate::scene::view::camera::Camera;
use iced::futures::executor::block_on;

const SIZE: u32 = 256;

/// Rows on one side of a selected horizontal line that the halo lights, with the halo
/// width `halo` and extra width `widen` in px.
fn halo_reach(device: &wgpu::Device, queue: &wgpu::Queue, halo: f32, widen: f32) -> u32 {
    let mut pipeline = Pipeline::new(device, queue, wgpu::TextureFormat::Rgba8Unorm);
    let bounds = Rectangle::with_size(Size::new(SIZE as f32, SIZE as f32));
    let mut camera = Camera::default();
    camera.fit_to_bounds(
        glam::Vec3::new(0.0, 0.0, 0.0),
        glam::Vec3::new(100.0, 100.0, 0.0),
        1.0,
    );
    let mut uniforms = Uniforms::new(&camera, bounds, false);
    uniforms.highlight_widen = widen;
    pipeline.ensure_depth_texture(device, Size::new(SIZE, SIZE));
    pipeline.upload_uniforms(device, queue, &uniforms);

    let line = WireModel {
        name: "line".into(),
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points: vec![[10.0, 50.0, 0.0], [90.0, 50.0, 0.0]].into(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let handle = document::Handle::new(100);
    pipeline.wire_handle_index = std::sync::Arc::new(rustc_hash::FxHashMap::from_iter([(
        handle.value(),
        vec![0],
    )]));
    let selected = rustc_hash::FxHashSet::from_iter([handle]);
    pipeline.upload_selected_wires(
        device,
        queue,
        &[line],
        &selected,
        &rustc_hash::FxHashSet::default(),
        &[],
        &rustc_hash::FxHashMap::default(),
        Some([1.0, 0.5, 0.0, 1.0]),
        None,
    );
    pipeline.prepare_wire_highlight_overlay(device, true, true);
    pipeline.upload_blit_uv(queue, [0.0, 0.0], [1.0, 1.0]);
    pipeline.upload_halo(queue, 1.0, widen, halo, true);

    let size = wgpu::Extent3d {
        width: SIZE,
        height: SIZE,
        depth_or_array_layers: 1,
    };
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("selection halo"),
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
        label: Some("selection halo readback"),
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
        bounds,
        rect,
        rect,
        [0., 0., 0., 1.],
        false,
        false,
        false,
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

    // In the middle column, the rows the halo lights on both sides of the
    // line; the line itself is left as the frame drew it (black here).
    let x = SIZE as usize / 2;
    let lit = (0..SIZE as usize)
        .filter(|&y| bytes[(y * SIZE as usize + x) * 4] > 8)
        .count() as u32;
    assert!(lit > 0, "the halo is drawn at all");
    lit / 2
}

#[test]
#[ignore = "requires a GPU adapter"]
fn the_selection_halo_reaches_as_far_as_its_width() {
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
        // Each width in Options lights its own number of rows, give or take
        // one, and each step widens the halo.
        let reach: Vec<u32> = (1..=14)
            .map(|width| halo_reach(&device, &queue, width as f32, 0.0))
            .collect();
        for (width, &rows) in (1..=14u32).zip(&reach) {
            assert!(
                (width.saturating_sub(1)..=width + 1).contains(&rows),
                "a {width} px halo lights {rows} rows, packed={packed}: {reach:?}"
            );
        }
        assert!(
            reach.windows(2).all(|pair| pair[1] > pair[0]),
            "each step of the halo width widens it, packed={packed}: {reach:?}"
        );
        let default = reach[7];
        let wide = halo_reach(&device, &queue, 8.0, 4.0);
        assert!(
            wide > default + 3,
            "the extra width still widens the halo: {wide} rows against {default}, packed={packed}"
        );
        assert!(
            block_on(validation.pop()).is_none(),
            "no validation error, packed={packed}"
        );
    }
}
