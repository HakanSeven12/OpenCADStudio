//! A selected text keeps the draw order: where a fill drawn after it covers
//! the text, the fill shows, not the text's highlight.

use super::*;
use crate::scene::view::camera::Camera;
use iced::futures::executor::block_on;

const SIZE: u32 = 256;
const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];

/// A filled quad of the text pipeline (the atlas's solid texel), white, over
/// `x0..x1`, `y0..y1` in clip space, at draw order `depth`.
fn text_quad(x0: f32, x1: f32, y0: f32, y1: f32, depth: f32) -> Vec<text_gpu::TextVertex> {
    let uv = crate::text::sdf_atlas::shared_solid_uv();
    let corner = |x: f32, y: f32| text_gpu::TextVertex {
        pos: [x, y, 0.5],
        pos_low: [0.0; 3],
        uv,
        color: [1.0; 4],
        draw_depth: depth,
        pen: 0.0,
        bg_rule: 0.0,
    };
    vec![corner(x0, y0), corner(x1, y0), corner(x1, y1), corner(x0, y1)]
}

/// The frame (RGBA8, `SIZE` square): a text across the middle, selected or
/// (`hover`) hovered,
/// and a green wipeout drawn after it over the text's right half.
fn render(device: &wgpu::Device, queue: &wgpu::Queue, hover: bool) -> Vec<u8> {
    use document::{entities::Wipeout, types::Vector2, EntityType};

    let mut pipeline = Pipeline::new(device, queue, wgpu::TextureFormat::Rgba8Unorm);
    let bounds = Rectangle::with_size(Size::new(SIZE as f32, SIZE as f32));
    let mut uniforms = Uniforms::new(&Camera::default(), bounds, false);
    uniforms.view_rot = glam::Mat4::IDENTITY;
    uniforms.eye_high = [0.; 3];
    uniforms.eye_low = [0.; 3];
    pipeline.ensure_depth_texture(device, Size::new(SIZE, SIZE));
    pipeline.upload_uniforms(device, queue, &uniforms);

    let verts = text_quad(-0.6, 0.6, -0.2, 0.2, 0.05);
    pipeline.upload_text(device, queue, &verts.into());

    let mut scene = crate::scene::Scene::new();
    scene.add_entity(EntityType::Wipeout(Box::new(Wipeout::polygonal(
        &[
            Vector2::new(0.0, -0.7),
            Vector2::new(0.7, -0.7),
            Vector2::new(0.7, 0.7),
            Vector2::new(0.0, 0.7),
        ],
        0.5,
    ))));
    let mut masks = scene.wipeout_models_arc().as_ref().clone();
    assert_eq!(masks.len(), 1);
    masks[0].color = GREEN;
    masks[0].draw_depth = 0.1;
    pipeline.upload_wipeouts(device, queue, &masks);

    // The wire's own glyphs carry no draw order: the base text gets it from
    // the depth map when gathered, and the highlight has to as well.
    let handle = document::Handle::new(100);
    let mut text = WireModel::solid(handle.value().to_string(), Vec::new(), [1.0; 4], false);
    text.text_verts = text_quad(-0.6, 0.6, -0.2, 0.2, 0.0);
    let depths = crate::scene::slot_table::DrawDepthMap::from_iter([(handle.value(), [0.05, 0.0])]);
    pipeline.wire_handle_index = std::sync::Arc::new(rustc_hash::FxHashMap::from_iter([(
        handle.value(),
        vec![0],
    )]));
    let lit = rustc_hash::FxHashSet::from_iter([handle]);
    let none = rustc_hash::FxHashSet::default();
    let (selected, hovered) = if hover { (&none, &lit) } else { (&lit, &none) };
    pipeline.upload_text_highlight(
        device,
        queue,
        HighlightSource {
            wires: &[text],
            selected,
            hovered,
            hover_exclude: selected,
            annotation_context_wires: &[],
            depth_map: &depths,
            selected_tint: Some([1.0, 0.5, 0.0, 1.0]),
        },
    );
    pipeline.prepare_wire_highlight_overlay(device, true, true);
    pipeline.upload_blit_uv(queue, [0.0, 0.0], [1.0, 1.0]);
    pipeline.upload_halo(queue, 1.0, 0.0, 4.0, true, Some([0.0, 0.0, 0.0]));

    let size = wgpu::Extent3d {
        width: SIZE,
        height: SIZE,
        depth_or_array_layers: 1,
    };
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("text highlight depth"),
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
        label: Some("text highlight depth readback"),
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

/// The pixels whose clip-space centre lies inside `x0..x1`, `y0..y1`.
fn pixels_in(bytes: &[u8], x0: f32, x1: f32, y0: f32, y1: f32) -> Vec<[u8; 3]> {
    let n = SIZE as usize;
    let mut out = Vec::new();
    for py in 0..n {
        for px in 0..n {
            let x = (px as f32 + 0.5) / SIZE as f32 * 2.0 - 1.0;
            let y = 1.0 - (py as f32 + 0.5) / SIZE as f32 * 2.0;
            if (x0..x1).contains(&x) && (y0..y1).contains(&y) {
                let at = (py * n + px) * 4;
                out.push([bytes[at], bytes[at + 1], bytes[at + 2]]);
            }
        }
    }
    out
}

#[test]
#[ignore = "requires a GPU adapter"]
fn text_highlight_shows_with_the_text_and_stays_under_a_fill_drawn_after_it() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&Default::default())).expect("GPU adapter");
    let (device, queue) =
        block_on(adapter.request_device(&Default::default())).expect("GPU device");
    for hover in [false, true] {
        let bytes = render(&device, &queue, hover);
        // The uncovered half is highlighted: its halo lights the black
        // background just above the text.
        let halo = pixels_in(&bytes, -0.5, -0.1, 0.205, 0.26);
        assert!(
            halo.iter().any(|p| p.iter().any(|&c| c > 40)),
            "the text's uncovered half has its halo (hover: {hover})"
        );
        // The fill drawn after the text is untouched by the text's highlight,
        // along the hidden text's edges too.
        let stray: Vec<_> = pixels_in(&bytes, 0.02, 0.68, -0.68, 0.68)
            .into_iter()
            .filter(|p| !(p[1] > 200 && p[0] < 40 && p[2] < 40))
            .collect();
        assert!(
            stray.is_empty(),
            "{} fill pixels show the covered text's highlight, e.g. {:?}",
            stray.len(),
            stray.first()
        );
    }
}
