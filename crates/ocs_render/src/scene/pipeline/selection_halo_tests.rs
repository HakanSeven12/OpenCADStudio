//! The selection halo reaches as far as the halo width set in Options.

use super::*;
use crate::scene::model::wire_model::WireModel;
use crate::scene::view::camera::Camera;
use iced::futures::executor::block_on;

const SIZE: u32 = 256;

/// Rows on one side of a selected horizontal line that the halo lights, with the halo
/// width `halo` and extra width `widen` in px.
fn halo_reach(device: &wgpu::Device, queue: &wgpu::Queue, halo: f32, widen: f32) -> u32 {
    let bytes = render_halo(
        device,
        queue,
        halo,
        widen,
        [[10.0, 50.0, 0.0], [90.0, 50.0, 0.0]],
    );
    // In the middle column, the rows the halo lights on both sides of the
    // line; the line itself is left as the frame drew it (black here).
    let x = SIZE as usize / 2;
    let lit = (0..SIZE as usize)
        .filter(|&y| bytes[(y * SIZE as usize + x) * 4] > 8)
        .count() as u32;
    assert!(lit > 0, "the halo is drawn at all");
    lit / 2
}

/// The frame (RGBA8, `SIZE` square) with the line between `points` selected,
/// the halo width `halo` and extra width `widen` in px.
fn render_halo(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    halo: f32,
    widen: f32,
    points: [[f32; 3]; 2],
) -> Vec<u8> {
    render_halo_over(device, queue, halo, widen, points, Some([0.0, 0.0, 0.0]), true)
}

/// [`render_halo`] with the halo told that the frame's plain background is
/// `backdrop` (the frame itself is cleared to black).
fn render_halo_over(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    halo: f32,
    widen: f32,
    points: [[f32; 3]; 2],
    backdrop: Option<[f32; 3]>,
    glow: bool,
) -> Vec<u8> {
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
            points: points.to_vec().into(),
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
        HighlightSource {
            wires: &[line],
            selected: &selected,
            hovered: &rustc_hash::FxHashSet::default(),
            hover_exclude: &selected,
            annotation_context_wires: &[],
            depth_map: &crate::scene::slot_table::DrawDepthMap::default(),
            selected_tint: Some([1.0, 0.5, 0.0, 1.0]),
        },
        None,
    );
    pipeline.upload_blit_uv(queue, [0.0, 0.0], [1.0, 1.0]);
    pipeline.upload_halo(queue, 1.0, widen, halo, glow, backdrop);
    pipeline.prepare_wire_highlight_overlay(device, true, true);
    if !glow {
        let targets = pipeline.wire_highlight_target.as_ref().unwrap();
        assert!(!targets.glow);
        assert_eq!(targets.halo.texture().width(), 1);
        assert_eq!(targets.rows.texture().width(), 1);
    }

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

/// Red (0..255) of the frame at `x`, `y`.
fn red(bytes: &[u8], x: usize, y: usize) -> f32 {
    f32::from(bytes[(y * SIZE as usize + x) * 4])
}

/// The straight line `(slope, offset)` fitted through `points`, and how far
/// the farthest point lies off it, across the line, in px.
fn fit_line(points: &[(f32, f32)]) -> (f32, f32, f32) {
    let count = points.len() as f32;
    let (mx, my) = points.iter().fold((0.0, 0.0), |(sx, sy), &(x, y)| {
        (sx + x / count, sy + y / count)
    });
    let (sxy, sxx) = points.iter().fold((0.0, 0.0), |(sxy, sxx), &(x, y)| {
        (sxy + (x - mx) * (y - my), sxx + (x - mx) * (x - mx))
    });
    let slope = sxy / sxx;
    let norm = (1.0 + slope * slope).sqrt();
    let worst = points
        .iter()
        .map(|&(x, y)| ((y - my - slope * (x - mx)) / norm).abs())
        .fold(0.0, f32::max);
    (slope, my - slope * mx, worst)
}

/// How a slanted line's halo is lit: the largest spread of red between
/// pixels at the same distance from the line (quarter-pixel bins, 2.5 to
/// 6 px out, inside the band), and how far the halo's outer edge (where red
/// crosses 70, between pixels) strays from a straight line, the worst of
/// both sides, in px. Stair steps show in both.
fn slanted_halo_evenness(bytes: &[u8]) -> (f32, f32) {
    let n = SIZE as usize;
    let columns = n / 4..n * 3 / 4;
    let crossing = |x: usize, from: usize, to: usize| -> Option<(f32, f32)> {
        let step = |y: usize| if to > from { y + 1 } else { y - 1 };
        let mut y = from;
        while y != to {
            let (a, b) = (red(bytes, x, y), red(bytes, x, step(y)));
            if (a < 70.0) != (b < 70.0) {
                let t = (70.0 - a) / (b - a);
                let sign = if to > from { 1.0 } else { -1.0 };
                return Some((x as f32 + 0.5, y as f32 + 0.5 + sign * t));
            }
            y = step(y);
        }
        None
    };
    let (mut centres, mut tops, mut bottoms) = (Vec::new(), Vec::new(), Vec::new());
    for x in columns.clone() {
        let lit: Vec<usize> = (0..n).filter(|&y| red(bytes, x, y) > 8.0).collect();
        let (Some(&top), Some(&bottom)) = (lit.first(), lit.last()) else {
            continue;
        };
        centres.push((x as f32 + 0.5, (top + bottom + 1) as f32 / 2.0));
        tops.extend(crossing(x, top.saturating_sub(2), top + 6));
        bottoms.extend(crossing(x, (bottom + 2).min(n - 1), bottom - 6));
    }
    assert!(centres.len() > n / 4, "the halo is drawn along the line");
    let (slope, offset, _) = fit_line(&centres);
    let norm = (1.0 + slope * slope).sqrt();
    let mut bins: std::collections::BTreeMap<i32, (f32, f32)> = Default::default();
    for x in columns {
        for y in 0..n {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let distance = (py - offset - slope * px).abs() / norm;
            if !(2.5..6.0).contains(&distance) {
                continue;
            }
            let bin = bins
                .entry((distance * 4.0) as i32)
                .or_insert((f32::MAX, f32::MIN));
            bin.0 = bin.0.min(red(bytes, x, y));
            bin.1 = bin.1.max(red(bytes, x, y));
        }
    }
    let spread = bins
        .values()
        .map(|(low, high)| high - low)
        .fold(0.0, f32::max);
    let wobble = fit_line(&tops).2.max(fit_line(&bottoms).2);
    (spread, wobble)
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

#[test]
#[ignore = "requires a GPU adapter"]
fn a_slanted_line_gets_a_smooth_halo() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&Default::default())).expect("GPU adapter");
    let (device, queue) =
        block_on(adapter.request_device(&Default::default())).expect("GPU device");
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    // About 30 degrees: the slope stair-steps a halo found in whole pixels.
    let bytes = render_halo(
        &device,
        &queue,
        8.0,
        0.0,
        [[10.0, 30.0, 0.0], [90.0, 76.0, 0.0]],
    );
    let (spread, wobble) = slanted_halo_evenness(&bytes);
    assert!(
        spread < 15.0,
        "pixels at the same distance from a slanted line get the same halo, \
         spread {spread} of 255"
    );
    assert!(
        wobble < 0.3,
        "the halo of a slanted line has a straight outer edge, {wobble} px off"
    );
    assert!(block_on(validation.pop()).is_none(), "no validation error");
}

/// How a nearly flat line's halo meets the line: the darkest pixel just
/// outside the line (0.75 to 1.25 px from its centre) over the brightest a
/// little farther out (1.5 to 2.5 px). A halo cut out of the line pixel by
/// pixel leaves black notches there, stepping along the line.
fn inner_edge_fill(bytes: &[u8], from: (f32, f32), to: (f32, f32)) -> f32 {
    let n = SIZE as usize;
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let len = (dx * dx + dy * dy).sqrt();
    let (mut low, mut high) = (f32::MAX, 0.0_f32);
    for x in n / 4..n * 3 / 4 {
        for y in 0..n {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let distance = ((px - from.0) * dy - (py - from.1) * dx).abs() / len;
            if (0.75..1.25).contains(&distance) {
                low = low.min(red(bytes, x, y));
            } else if (1.5..2.5).contains(&distance) {
                high = high.max(red(bytes, x, y));
            }
        }
    }
    assert!(high > 32.0, "the halo is drawn beside the line");
    low / high
}

#[test]
#[ignore = "requires a GPU adapter"]
fn a_nearly_flat_line_meets_its_halo_without_notches() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&Default::default())).expect("GPU adapter");
    let (device, queue) =
        block_on(adapter.request_device(&Default::default())).expect("GPU device");
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    // A shallow slope steps one pixel row every few dozen columns, like a
    // long arc near its bottom.
    let bytes = render_halo(
        &device,
        &queue,
        8.0,
        0.0,
        [[5.0, 48.0, 0.0], [95.0, 50.5, 0.0]],
    );
    // Screen space of those model points: the camera fits 0..100 to the frame.
    let to_px = |x: f32, y: f32| {
        let s = SIZE as f32 / 100.0;
        (x * s, SIZE as f32 - y * s)
    };
    let fill = inner_edge_fill(&bytes, to_px(5.0, 48.0), to_px(95.0, 50.5));
    assert!(
        fill > 0.5,
        "the halo reaches the line's edge everywhere, darkest {fill} of the band"
    );
    assert!(block_on(validation.pop()).is_none(), "no validation error");
}

/// The halo is laid only over the frame's bare background: where the frame
/// draws something else (another object over or beside the highlighted one)
/// that keeps its own colour. Here the frame is all black; told the
/// background is white, every pixel counts as another object's.
#[test]
#[ignore = "requires a GPU adapter"]
fn the_halo_stays_behind_what_else_the_frame_draws() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&Default::default())).expect("GPU adapter");
    let (device, queue) =
        block_on(adapter.request_device(&Default::default())).expect("GPU device");
    let line = [[10.0, 50.0, 0.0], [90.0, 50.0, 0.0]];
    // Pixels lit more than two rows away from the line: its own edge
    // pixels keep their share of the halo.
    let lit = |bytes: &[u8]| {
        bytes
            .chunks(4)
            .enumerate()
            .filter(|(i, px)| (i / SIZE as usize).abs_diff(SIZE as usize / 2) > 2 && px[0] > 8)
            .count()
    };
    let over_background = render_halo_over(&device, &queue, 8.0, 0.0, line, Some([0.0; 3]), true);
    let over_objects = render_halo_over(&device, &queue, 8.0, 0.0, line, Some([1.0; 3]), true);
    let unknown = render_halo_over(&device, &queue, 8.0, 0.0, line, None, true);
    assert!(lit(&over_background) > 1000, "the halo is drawn over bare background");
    assert_eq!(lit(&over_objects), 0, "the halo stays behind other objects");
    assert_eq!(
        lit(&unknown),
        lit(&over_background),
        "without a plain background the halo is laid over everything"
    );
}

#[test]
#[ignore = "requires a GPU adapter"]
fn disabling_glow_still_recolours_the_selected_line() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&Default::default())).expect("GPU adapter");
    let (device, queue) =
        block_on(adapter.request_device(&Default::default())).expect("GPU device");
    let line = [[10.0, 50.0, 0.0], [90.0, 50.0, 0.0]];
    let bytes = render_halo_over(&device, &queue, 8.0, 0.0, line, None, false);
    let mid = SIZE as usize / 2;
    let lit = (0..SIZE as usize).filter(|&y| red(&bytes, mid, y) > 8.0).count();
    assert!((1..=4).contains(&lit), "expected a tinted line with no halo, got {lit} rows");
}
