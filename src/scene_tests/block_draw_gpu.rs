//! Copies of a block through the real block-wire pipelines, storage and
//! packed: the lines of a block that share their copies and their look, and
//! that the block draws one after another, are drawn together, and every
//! copy still shows.
use crate::display::wire_model::WireModel;
use crate::scene::model::instance_model::RenderInstance;
use crate::scene::pipeline::*;
use crate::scene::view::camera::Camera;
use iced::futures::executor::block_on;
use iced::wgpu;
use iced::{Rectangle, Size};

const SIZE: u32 = 512;
const WHITE: [f32; 4] = [1.0; 4];
const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];

/// Line `source` of the copy owned by `insert`, moved down by `drop`: a
/// horizontal line at height `y` from `x0` to `x1` in the first copy.
fn copy_line(
    insert: u32,
    source: u64,
    drop: f32,
    y: f32,
    x: [f32; 2],
    color: [f32; 4],
) -> WireModel {
    let points = vec![[x[0], y - drop, 0.5], [x[1], y - drop, 0.5]];
    let mut wire = WireModel::solid(insert.to_string(), points, color, false);
    wire.render_instance = Some(Box::new(RenderInstance {
        source_id: source,
        translation: [0.0, -f64::from(drop), 0.0],
    }));
    wire
}

/// Two copies of a block holding two lines, the second copy half the view
/// lower. `second_line` gives the colour of the second line in each copy, or
/// `None` where that copy lacks it.
fn two_copies(second_line: [Option<[f32; 4]>; 2]) -> Vec<WireModel> {
    let mut wires = Vec::new();
    for (copy, color) in second_line.into_iter().enumerate() {
        let drop = 0.5 * copy as f32;
        let insert = copy as u32 + 1;
        wires.push(copy_line(insert, 10, drop, 0.5, [-0.8, -0.2], WHITE));
        if let Some(color) = color {
            wires.push(copy_line(insert, 11, drop, 0.3, [0.2, 0.8], color));
        }
    }
    wires
}

/// Three copies of a block holding two lines of one look, all three in
/// reference `1` (as the cells of one multiple insert are), each copy half
/// the view lower than the one before, moved `dx` to the right.
fn three_copies_of_one_reference(dx: f32) -> Vec<WireModel> {
    let mut wires = Vec::new();
    for copy in 0..3 {
        let drop = 0.5 * copy as f32;
        for (source, y, x) in [(10, 0.5, [-0.8, -0.2]), (11, 0.3, [0.2, 0.8])] {
            let mut line = copy_line(1, source, drop, y, x, WHITE);
            for point in &mut line.points {
                point[0] += dx;
            }
            if let Some(instance) = line.render_instance.as_mut() {
                instance.translation[0] += f64::from(dx);
            }
            wires.push(line);
        }
    }
    wires
}

/// One copy of a block, reference `1`, that draws a red line, then the same
/// white line twice over it, at ranks 1 and 2, moved `dx` to the right. They
/// are listed second white line, red line, first white line: not the block's
/// draw order, in which the two white lines follow one another.
fn a_line_drawn_twice(dx: f32) -> Vec<WireModel> {
    let (y, red) = (row_middle(128), column_middle(192));
    let lines = [
        (12, 2.0, [[-0.8, y], [0.8, y]], WHITE),
        (11, 0.0, [[red, 0.6], [red, 0.2]], RED),
        (10, 1.0, [[-0.8, y], [0.8, y]], WHITE),
    ];
    lines
        .into_iter()
        .map(|(source, rank, ends, color)| {
            let points = ends.iter().map(|[x, y]| [x + dx, *y, 0.5]).collect();
            let mut line = WireModel::solid("1".into(), points, color, false);
            line.render_instance = Some(Box::new(RenderInstance {
                source_id: source,
                translation: [f64::from(dx), 0.0, 0.0],
            }));
            line.set_depth_override(Some(rank));
            line
        })
        .collect()
}

/// Two copies of a block holding two thin dashed lines of one look, the
/// second longer than the first, the second copy half the view lower.
fn dashed_copies() -> Vec<WireModel> {
    let mut wires = Vec::new();
    for copy in 0..2 {
        let drop = 0.5 * copy as f32;
        for (source, y, x) in [(10, 0.5, [-0.8, -0.2]), (11, 0.3, [0.1, 0.8])] {
            let mut line = copy_line(copy + 1, source, drop, y, x, WHITE);
            line.set_dash_pattern(0.2, [0.1, -0.1, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
            line.plinegen = true;
            wires.push(line);
        }
    }
    wires
}

fn row(y: f32) -> usize {
    ((1.0 - y) * 0.5 * SIZE as f32) as usize
}

fn column(x: f32) -> usize {
    ((x * 0.5 + 0.5) * SIZE as f32) as usize
}

/// What is drawn nearest to NDC (x, y), within a few rows: "white", "red",
/// "nothing", or the pixel when it is neither. A hairline straddling two rows
/// lights each about halfway, so the hue decides, not the brightness.
fn seen(bytes: &[u8], x: f32, y: f32) -> String {
    let (r, c) = (row(y), column(x));
    let brightest = (r.saturating_sub(3)..r + 4)
        .map(|r| {
            let at = (r * SIZE as usize + c) * 4;
            [bytes[at], bytes[at + 1], bytes[at + 2]]
        })
        .max_by_key(|pixel| pixel.iter().map(|&channel| u32::from(channel)).sum::<u32>())
        .unwrap();
    match brightest {
        [r, g, b] if r > 90 && r == g && g == b => "white".into(),
        [r, g, b] if r > 90 && g < 20 && b < 20 => "red".into(),
        [r, g, b] if r < 20 && g < 20 && b < 20 => "nothing".into(),
        other => format!("{other:?}"),
    }
}

/// NDC height of the middle of pixel row `row`: a hairline there covers
/// that row alone, so where two cross the one in front shows unmixed.
fn row_middle(row: usize) -> f32 {
    1.0 - (row as f32 + 0.5) / (0.5 * SIZE as f32)
}

/// Two copies of a block whose two white lines have their own place in the
/// block's draw order, and a red line drawn between them: under the second
/// line of the first copy, over its first line, and under the second copy.
fn ranked_copies_and_a_line_between() -> (Vec<WireModel>, crate::scene::slot_table::DrawDepthMap) {
    let mut wires = Vec::new();
    for (copy, insert) in [(0, 1), (1, 3)] {
        let drop = 0.5 * copy as f32;
        for (source, y, rank) in [(10, row_middle(128), 0.0), (11, row_middle(179), 1.0)] {
            let mut line = copy_line(insert, source, drop, y, [-0.8, 0.8], WHITE);
            line.set_depth_override(Some(rank));
            wires.push(line);
        }
    }
    let x = 0.5 / (0.5 * SIZE as f32);
    wires.push(WireModel::solid(
        "2".into(),
        vec![[x, 0.9, 0.5], [x, -0.9, 0.5]],
        RED,
        false,
    ));
    let depths = [(1, [0.2, 0.1]), (2, [0.25, 0.0]), (3, [0.6, 0.1])]
        .into_iter()
        .collect();
    (wires, depths)
}

/// NDC x of the middle of pixel column `column`.
fn column_middle(column: usize) -> f32 {
    (column as f32 + 0.5) / (0.5 * SIZE as f32) - 1.0
}

/// The pixel columns the plot dashes along the horizontal `line`, as
/// [from, to].
fn plotted_dashes(line: &WireModel) -> Vec<[f32; 2]> {
    let dashes = wire_gpu::wire_distances(line);
    let to_column = |x: f32| (x * 0.5 + 0.5) * SIZE as f32;
    let [a, b] = [line.points[0][0], line.points[1][0]];
    crate::output::pdf_export::dash_ranges(
        dashes.dists[0],
        dashes.dists[1],
        dashes.run_totals[0],
        line.pattern_length(),
        &line.pattern(),
        0.0,
    )
    .into_iter()
    .map(|[from, to]| [to_column(a + (b - a) * from), to_column(a + (b - a) * to)])
    .collect()
}

/// Two copies of a block that draws two white lines, along rows 128 and 179,
/// then two red lines over them, down columns 192 and 320. Both red lines
/// cross both white ones. They are listed white, red, white, red, as the
/// block cache's style map may list them: not the block's draw order.
fn copies_listed_out_of_draw_order() -> (Vec<WireModel>, crate::scene::slot_table::DrawDepthMap) {
    let (first, second) = (row_middle(128), row_middle(179));
    let (a, b) = (column_middle(192), column_middle(320));
    let mut wires = Vec::new();
    for (copy, insert) in [(0, 1), (1, 3)] {
        let drop = 0.5 * copy as f32;
        let lines = [
            (10, 0.0, [[-0.8, first], [0.8, first]], WHITE),
            (11, 2.0, [[a, 0.6], [a, 0.2]], RED),
            (12, 1.0, [[-0.8, second], [0.8, second]], WHITE),
            (13, 3.0, [[b, 0.6], [b, 0.2]], RED),
        ];
        for (source, rank, ends, color) in lines {
            let points = ends.iter().map(|[x, y]| [*x, y - drop, 0.5]).collect();
            let mut line = WireModel::solid(insert.to_string(), points, color, false);
            line.render_instance = Some(Box::new(RenderInstance {
                source_id: source,
                translation: [0.0, -f64::from(drop), 0.0],
            }));
            line.set_depth_override(Some(rank));
            wires.push(line);
        }
    }
    let depths = [(1, [0.2, 0.1]), (3, [0.6, 0.1])].into_iter().collect();
    (wires, depths)
}

/// One copy of a block, reference `1`, that draws a white line along row
/// 128, a red line down column 192 over it, and a white line over the red
/// one, along the edge between rows 178 and 179, so that its antialiased
/// edge lights both rows about halfway. They are listed both white lines
/// first, as the block cache's style map may list them.
fn a_white_line_over_a_red_one() -> Vec<WireModel> {
    let (first, edge) = (row_middle(128), 1.0 - 179.0 / (0.5 * SIZE as f32));
    let red = column_middle(192);
    let lines = [
        (10, 0.0, [[-0.8, first], [0.8, first]], WHITE),
        (12, 2.0, [[-0.8, edge], [0.8, edge]], WHITE),
        (11, 1.0, [[red, 0.6], [red, 0.2]], RED),
    ];
    lines
        .into_iter()
        .map(|(source, rank, ends, color)| {
            let points = ends.iter().map(|[x, y]| [*x, *y, 0.5]).collect();
            let mut line = WireModel::solid("1".into(), points, color, false);
            line.render_instance = Some(Box::new(RenderInstance {
                source_id: source,
                translation: [0.0; 3],
            }));
            line.set_depth_override(Some(rank));
            line
        })
        .collect()
}

/// [`a_white_line_over_a_red_one`] listed as the block cache may list a copy
/// that also holds the edge of a 3D face, at the left of the view: the last
/// white line, the edge, the first white line, the red line.
fn a_white_line_over_a_red_one_and_a_mesh_edge() -> Vec<WireModel> {
    let mut edge = WireModel::solid(
        "1".into(),
        vec![[-0.9, 0.6, 0.5], [-0.9, 0.4, 0.5], [-0.85, 0.4, 0.5]],
        WHITE,
        false,
    );
    edge.fill_is_3d = true;
    edge.render_instance = Some(Box::new(RenderInstance {
        source_id: 14,
        translation: [0.0; 3],
    }));
    let mut lines = a_white_line_over_a_red_one();
    let (red, last) = (lines.pop().unwrap(), lines.pop().unwrap());
    let first = lines.pop().unwrap();
    vec![last, edge, first, red]
}

/// The pixel at `column`, `row`.
fn pixel(bytes: &[u8], column: usize, row: usize) -> [u8; 3] {
    let at = (row * SIZE as usize + column) * 4;
    [bytes[at], bytes[at + 1], bytes[at + 2]]
}

struct Drawn {
    batches: Vec<(u32, u32)>,
    bytes: Vec<u8>,
}

fn draw(device: &wgpu::Device, queue: &wgpu::Queue, wires: &[WireModel]) -> Drawn {
    draw_in_order(device, queue, wires, &Default::default())
}

fn draw_in_order(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    wires: &[WireModel],
    depths: &crate::scene::slot_table::DrawDepthMap,
) -> Drawn {
    let (mut pipeline, bounds) = viewport(device, queue);
    let mut block_geometry = wire_gpu::BlockGeometryCache::default();
    let (plain, blocks, _, circles, ellipses) =
        pipeline.build_wire_buffers(device, queue, wires, depths, &mut block_geometry);
    let batches = batches(&blocks);
    pipeline.gpu_wires = plain;
    pipeline.gpu_block_wires = blocks;
    pipeline.gpu_circles = circles;
    pipeline.gpu_ellipses = ellipses;
    let bytes = pixels(&mut pipeline, device, queue, bounds);
    Drawn { batches, bytes }
}

/// Upload the copies `wires` draws, then move them in place to where `moved`
/// draws them, as an edit of reference `1` does.
fn draw_and_move_in_place(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    wires: &[WireModel],
    moved: &[WireModel],
    depths: &crate::scene::slot_table::DrawDepthMap,
) -> (Drawn, Result<usize, &'static str>) {
    use crate::scene::{ChangeKind, WireGpuPatch};
    use document::Handle;
    use std::sync::Arc;
    let (mut pipeline, bounds) = viewport(device, queue);
    let mut placements = Vec::new();
    for wire in wires {
        wire_gpu::push_block_refs(wire, &mut placements);
    }
    let mut block_geometry = wire_gpu::BlockGeometryCache::default();
    let (blocks, tracking) = pipeline.upload_block_wires_tracked(
        device,
        queue,
        &placements,
        depths,
        &mut block_geometry,
    );
    let batches = batches(&blocks);
    pipeline.gpu_block_wires = Arc::new(blocks);
    pipeline.record_analytic_slots(tracking, Vec::new(), Vec::new(), 0);
    let reference = Handle::new(1);
    let patch = WireGpuPatch {
        preserve_hidden: false,
        changes: Arc::new(vec![(reference, ChangeKind::Modified)]),
        runs: Arc::new(
            [(reference, Arc::new(moved.to_vec()))]
                .into_iter()
                .collect(),
        ),
        index_edits: Arc::new(Vec::new()),
        new_handles_are_suffix: false,
        face_pass_changed: false,
        text_pass_changed: false,
        rebuild_handle_index: false,
    };
    let patched = pipeline.patch_analytic_in_place(queue, &patch, depths, 0);
    let bytes = pixels(&mut pipeline, device, queue, bounds);
    (Drawn { batches, bytes }, patched)
}

/// Each block batch as (segments, placements).
fn batches(blocks: &[BlockWireGpu]) -> Vec<(u32, u32)> {
    blocks
        .iter()
        .map(|batch| (batch.vertex_count / 6, batch.instance_count))
        .collect()
}

/// A pipeline whose view shows NDC as world coordinates, one pixel being
/// `2 / SIZE` across.
fn viewport(device: &wgpu::Device, queue: &wgpu::Queue) -> (Pipeline, Rectangle<f32>) {
    let mut pipeline = Pipeline::new(device, queue, wgpu::TextureFormat::Rgba8Unorm);
    let bounds = Rectangle::with_size(Size::new(SIZE as f32, SIZE as f32));
    let mut uniforms = Uniforms::new(&Camera::default(), bounds, false);
    uniforms.view_rot = glam::Mat4::IDENTITY;
    uniforms.eye_high = [0.; 3];
    uniforms.eye_low = [0.; 3];
    uniforms.world_per_pixel = 2.0 / SIZE as f32;
    pipeline.ensure_depth_texture(device, Size::new(SIZE, SIZE));
    pipeline.upload_uniforms(device, queue, &uniforms);
    (pipeline, bounds)
}

/// Render what `pipeline` holds and read the pixels back.
fn pixels(
    pipeline: &mut Pipeline,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    bounds: Rectangle<f32>,
) -> Vec<u8> {
    let size = wgpu::Extent3d {
        width: SIZE,
        height: SIZE,
        depth_or_array_layers: 1,
    };
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("block pixels"),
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
        label: Some("block readback"),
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
    if let Ok(path) = std::env::var("OCS_BLOCK_TEST_IMAGES") {
        let path = std::path::Path::new(&path);
        std::fs::create_dir_all(path).unwrap();
        let name = format!(
            "blocks-{}.png",
            path.read_dir().map_or(0, |dir| dir.count())
        );
        image::save_buffer(path.join(name), &bytes, SIZE, SIZE, image::ColorType::Rgba8).unwrap();
    }
    bytes
}

/// Run `check` on a storage-mode device and on a packed-mode one.
fn on_both_modes(check: impl Fn(&wgpu::Device, &wgpu::Queue, &str)) {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&Default::default())).expect("GPU adapter");
    for packed in [false, true] {
        let mut limits = adapter.limits();
        // As the window's device: iced asks for no more.
        limits.max_bind_groups = 2;
        if packed {
            limits.max_storage_buffers_per_shader_stage = 0;
        }
        let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: limits,
            ..Default::default()
        }))
        .expect("GPU device");
        let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
        check(&device, &queue, if packed { "packed" } else { "storage" });
        assert!(
            block_on(validation.pop()).is_none(),
            "GPU validation failed"
        );
    }
}

#[test]
#[ignore = "requires a GPU adapter"]
fn the_lines_of_a_block_copied_twice_are_one_draw() {
    on_both_modes(|device, queue, mode| {
        let drawn = draw(device, queue, &two_copies([Some(WHITE), Some(WHITE)]));
        assert_eq!(
            drawn.batches,
            vec![(2, 2)],
            "{mode}: both lines, both copies, one draw"
        );
        for drop in [0.0, 0.5] {
            assert_eq!(
                seen(&drawn.bytes, -0.5, 0.5 - drop),
                "white",
                "{mode}: first line, drop {drop}"
            );
            assert_eq!(
                seen(&drawn.bytes, 0.5, 0.3 - drop),
                "white",
                "{mode}: second line, drop {drop}"
            );
        }
    });
}

#[test]
#[ignore = "requires a GPU adapter"]
fn dashed_lines_of_one_look_but_other_lengths_are_one_draw() {
    on_both_modes(|device, queue, mode| {
        let wires = dashed_copies();
        let drawn = draw(device, queue, &wires);
        assert_eq!(
            drawn.batches,
            vec![(2, 2)],
            "{mode}: both lines, both copies, one draw"
        );
        // Each line of each copy still dashes along its own length. A few
        // pixels either side of a dash end hold its cap and antialiasing.
        const MARGIN: f32 = 4.0;
        for line in &wires {
            let y = line.points[0][1];
            let dashes = plotted_dashes(line);
            let [start, end] =
                [line.points[0][0], line.points[1][0]].map(|x| (x * 0.5 + 0.5) * SIZE as f32);
            let wrong: Vec<usize> = (start.ceil() as usize..end.floor() as usize)
                .filter(|&column| {
                    let at = column as f32 + 0.5;
                    let inside = dashes
                        .iter()
                        .any(|[from, to]| at >= from + MARGIN && at <= to - MARGIN);
                    let outside = dashes
                        .iter()
                        .all(|[from, to]| at <= from - MARGIN || at >= to + MARGIN);
                    let lit = seen(&drawn.bytes, column_middle(column), y) != "nothing";
                    (inside && !lit) || (outside && lit)
                })
                .collect();
            assert!(
                wrong.is_empty(),
                "{mode}: the line at {y} dashes at {dashes:?}, but columns {wrong:?} differ"
            );
        }
    });
}

#[test]
#[ignore = "requires a GPU adapter"]
fn a_line_of_another_colour_keeps_its_own_draw() {
    on_both_modes(|device, queue, mode| {
        let drawn = draw(device, queue, &two_copies([Some(RED), Some(RED)]));
        assert_eq!(drawn.batches, vec![(1, 2), (1, 2)], "{mode}");
        for drop in [0.0, 0.5] {
            assert_eq!(
                seen(&drawn.bytes, -0.5, 0.5 - drop),
                "white",
                "{mode}: drop {drop}"
            );
            assert_eq!(
                seen(&drawn.bytes, 0.5, 0.3 - drop),
                "red",
                "{mode}: drop {drop}"
            );
        }
    });
}

#[test]
#[ignore = "requires a GPU adapter"]
fn a_line_only_one_copy_holds_keeps_its_own_draw() {
    on_both_modes(|device, queue, mode| {
        let drawn = draw(device, queue, &two_copies([Some(WHITE), None]));
        assert_eq!(drawn.batches, vec![(1, 2), (1, 1)], "{mode}");
        assert_eq!(
            seen(&drawn.bytes, 0.5, 0.3),
            "white",
            "{mode}: the copy that has it"
        );
        assert_eq!(
            seen(&drawn.bytes, 0.5, -0.2),
            "nothing",
            "{mode}: the copy that lacks it"
        );
        assert_eq!(
            seen(&drawn.bytes, -0.5, 0.0),
            "white",
            "{mode}: the first line of that copy"
        );
    });
}

#[test]
#[ignore = "requires a GPU adapter"]
fn lines_of_a_block_in_their_own_draw_order_are_one_draw() {
    on_both_modes(|device, queue, mode| {
        let (wires, depths) = ranked_copies_and_a_line_between();
        let drawn = draw_in_order(device, queue, &wires, &depths);
        assert_eq!(
            drawn.batches,
            vec![(2, 2)],
            "{mode}: both lines, both copies, one draw"
        );
        let x = 0.5 / (0.5 * SIZE as f32);
        let first = row_middle(128);
        let second = row_middle(179);
        assert_eq!(
            seen(&drawn.bytes, x, first),
            "red",
            "{mode}: the red line covers the first line of the first copy"
        );
        assert_eq!(
            seen(&drawn.bytes, x, second),
            "white",
            "{mode}: the second line of the first copy covers the red line"
        );
        for y in [first - 0.5, second - 0.5] {
            assert_eq!(
                seen(&drawn.bytes, x, y),
                "white",
                "{mode}: the second copy covers the red line at {y}"
            );
        }
        assert_eq!(seen(&drawn.bytes, -0.5, first), "white", "{mode}");
    });
}

#[test]
#[ignore = "requires a GPU adapter"]
fn lines_of_one_look_the_block_draws_one_after_another_are_one_draw() {
    on_both_modes(|device, queue, mode| {
        let (wires, depths) = copies_listed_out_of_draw_order();
        // Where the lines of a copy tie in depth, the order they are drawn
        // in alone decides which covers which.
        let tied = [(1, [0.2, 0.0]), (3, [0.6, 0.0])].into_iter().collect();
        for (depths, how) in [(depths, "ranked"), (tied, "tied")] {
            check_white_then_red(device, queue, mode, how, &wires, &depths);
        }
    });
}

/// Draw `wires`, [`copies_listed_out_of_draw_order`], at `depths`, and check
/// that the white lines are one draw, the red ones another, and that both
/// red lines cover both white ones in both copies.
fn check_white_then_red(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    mode: &str,
    how: &str,
    wires: &[WireModel],
    depths: &crate::scene::slot_table::DrawDepthMap,
) {
    let drawn = draw_in_order(device, queue, wires, depths);
    assert_eq!(
        drawn.batches,
        vec![(2, 2), (2, 2)],
        "{mode}, {how}: the white lines are one draw and the red ones another"
    );
    let (a, b) = (column_middle(192), column_middle(320));
    for drop in [0.0, 0.5] {
        let (first, second) = (row_middle(128) - drop, row_middle(179) - drop);
        for (x, y, what, why) in [
            (-0.5, first, "white", "the first white line"),
            (-0.5, second, "white", "the second white line"),
            (a, 0.55 - drop, "red", "the first red line"),
            (b, 0.55 - drop, "red", "the second red line"),
            (
                a,
                first,
                "red",
                "the first red line covers the first white one",
            ),
            (
                a,
                second,
                "red",
                "the first red line covers the second white one",
            ),
            (
                b,
                first,
                "red",
                "the second red line covers the first white one",
            ),
            (
                b,
                second,
                "red",
                "the second red line covers the second white one",
            ),
        ] {
            assert_eq!(
                seen(&drawn.bytes, x, y),
                what,
                "{mode}, {how}, drop {drop}: {why}"
            );
        }
    }
}

#[test]
#[ignore = "requires a GPU adapter"]
fn a_line_drawn_between_two_of_another_look_keeps_its_place() {
    on_both_modes(|device, queue, mode| {
        let depths = [(1, [0.2, 0.1])].into_iter().collect();
        let drawn = draw_in_order(device, queue, &a_white_line_over_a_red_one(), &depths);
        // Where the edge of the last white line crosses the red line, it
        // blends over the red line drawn before it.
        for row in [178, 179] {
            let [r, g, b] = pixel(&drawn.bytes, 192, row);
            assert!(
                r > 230 && g == b && (40..=215).contains(&g),
                "{mode}: the edge of the white line over the red one at row {row} is {:?}",
                [r, g, b]
            );
        }
        assert_eq!(
            drawn.batches,
            vec![(1, 1), (1, 1), (1, 1)],
            "{mode}: the red line keeps its draw between the white ones"
        );
        assert_eq!(
            seen(&drawn.bytes, column_middle(192), row_middle(128)),
            "red",
            "{mode}: the red line covers the first white one"
        );
    });
}

#[test]
#[ignore = "requires a GPU adapter"]
fn a_mesh_edge_listed_among_the_lines_of_its_copy_leaves_them_in_draw_order() {
    on_both_modes(|device, queue, mode| {
        let depths = [(1, [0.2, 0.1])].into_iter().collect();
        let wires = a_white_line_over_a_red_one_and_a_mesh_edge();
        let drawn = draw_in_order(device, queue, &wires, &depths);
        for row in [178, 179] {
            let [r, g, b] = pixel(&drawn.bytes, 192, row);
            assert!(
                r > 230 && g == b && (40..=215).contains(&g),
                "{mode}: the edge of the white line over the red one at row {row} is {:?}",
                [r, g, b]
            );
        }
        assert_eq!(
            drawn.batches,
            vec![(2, 1), (1, 1), (1, 1), (1, 1)],
            "{mode}: the mesh edge, behind the lines, first; then the lines in the block's draw order"
        );
    });
}

#[test]
#[ignore = "requires a GPU adapter"]
fn copies_whose_lines_share_a_draw_all_move_in_place() {
    on_both_modes(|device, queue, mode| {
        let (drawn, patched) = draw_and_move_in_place(
            device,
            queue,
            &three_copies_of_one_reference(0.0),
            &three_copies_of_one_reference(0.1),
            &Default::default(),
        );
        assert_eq!(
            drawn.batches,
            vec![(2, 3)],
            "{mode}: both lines, all three copies, one draw"
        );
        assert!(
            patched.is_ok(),
            "{mode}: the move is patched in place: {patched:?}"
        );
        for drop in [0.0, 0.5, 1.0] {
            for (x, y, what) in [
                (-0.15, 0.5, "white"),
                (-0.75, 0.5, "nothing"),
                (0.85, 0.3, "white"),
                (0.25, 0.3, "nothing"),
            ] {
                assert_eq!(
                    seen(&drawn.bytes, x, y - drop),
                    what,
                    "{mode}: copy {drop} at x {x}, line at {y}"
                );
            }
        }
    });
}

#[test]
#[ignore = "requires a GPU adapter"]
fn a_line_a_block_holds_twice_moves_in_place() {
    on_both_modes(|device, queue, mode| {
        let dx = 32.0 / (0.5 * SIZE as f32);
        // The edit lists the lines in another order than the upload did, so
        // each white line has to find the slot of its own rank.
        let mut moved = a_line_drawn_twice(dx);
        moved.reverse();
        let (drawn, patched) = draw_and_move_in_place(
            device,
            queue,
            &a_line_drawn_twice(0.0),
            &moved,
            &[(1, [0.2, 0.1])].into_iter().collect(),
        );
        let mut batches = drawn.batches.clone();
        batches.sort();
        assert_eq!(
            batches,
            vec![(1, 1), (2, 1)],
            "{mode}: the white line and its double are one draw"
        );
        assert!(
            patched.is_ok(),
            "{mode}: the move is patched in place: {patched:?}"
        );
        let (y, red) = (row_middle(128), column_middle(192) + dx);
        for (x, y, what, why) in [
            (0.85, y, "white", "the white line moved right"),
            (-0.75, y, "nothing", "the white line left its old start"),
            (red, 0.55, "red", "the red line moved right"),
            (red - dx, 0.55, "nothing", "the red line left its old place"),
            (red, y, "white", "the white lines cover the red one"),
        ] {
            assert_eq!(seen(&drawn.bytes, x, y), what, "{mode}: {why}");
        }
    });
}

/// 60 blocks of a few crossing lines each: every block its own colours, some
/// see-through, some dashed, placed once or twice.
fn many_small_blocks() -> Vec<WireModel> {
    let mut wires = Vec::new();
    for block in 0..60u32 {
        let at = block as f32 / 60.0;
        for copy in 0..1 + block % 2 {
            let drop = 0.07 * copy as f32;
            for (line, x) in [[-0.9, 0.7 - at], [-0.6 + at, 0.9]].into_iter().enumerate() {
                let alpha = if block % 5 == 0 { 0.5 } else { 1.0 };
                let color = [at, 1.0 - at, line as f32, alpha];
                let source = u64::from(block) * 10 + line as u64;
                let mut wire = copy_line(block + 1, source, drop, 0.9 - 1.7 * at, x, color);
                let slope = if line == 0 { 0.6 } else { -0.4 };
                wire.points[1][1] += slope;
                if block % 7 == 0 {
                    wire.set_dash_pattern(0.1, [0.06, -0.04, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
                }
                wires.push(wire);
            }
        }
    }
    wires
}

#[test]
#[ignore = "requires a GPU adapter"]
fn many_small_block_draws_go_in_one_command_and_look_the_same() {
    on_both_modes(|device, queue, mode| {
        let wires = many_small_blocks();
        let mut depths = crate::scene::slot_table::DrawDepthMap::default();
        for block in 1..=60u64 {
            depths.insert(block, [block as f32 / 100.0, 0.001]);
        }
        let mut images = Vec::new();
        for one_by_one in [false, true] {
            let (mut pipeline, bounds) = viewport(device, queue);
            let mut cache = wire_gpu::BlockGeometryCache::default();
            let (_, mut blocks, ..) =
                pipeline.build_wire_buffers(device, queue, &wires, &depths, &mut cache);
            assert!(blocks.len() >= 60, "{mode}: {} batches", blocks.len());
            if one_by_one {
                let list = std::sync::Arc::get_mut(&mut blocks).expect("this test's own");
                wire_gpu::draw_one_by_one(list);
            }
            pipeline.gpu_block_wires = blocks;
            let counts = pipeline.draw_counts();
            let one = counts.contains(" blocks=1 ");
            assert_eq!(one, mode == "storage" && !one_by_one, "{mode}: {counts}");
            images.push(pixels(&mut pipeline, device, queue, bounds));
        }
        assert!(images[0].chunks(4).filter(|p| p[..3] != [0; 3]).count() > 5000, "{mode}");
        assert!(images[0] == images[1], "{mode}: the run draws what its batches drew");
    });
}

#[test]
#[ignore = "requires a GPU adapter"]
fn a_block_drawn_by_a_run_moves_in_place() {
    on_both_modes(|device, queue, mode| {
        let lines = |first: f32| -> Vec<WireModel> {
            (0..12u32)
                .map(|n| {
                    let y = if n == 0 { first } else { 0.5 - 0.1 * n as f32 };
                    let color = if n % 2 == 0 { WHITE } else { RED };
                    copy_line(n + 1, u64::from(n), 0.8 - y, 0.8, [-0.8, 0.8], color)
                })
                .collect()
        };
        let (before, after) = (lines(0.6), lines(0.8));
        let (drawn, patched) =
            draw_and_move_in_place(device, queue, &before, &after[..1], &Default::default());
        assert_eq!(patched, Ok(1), "{mode}");
        assert_eq!(drawn.batches.len(), 12, "{mode}");
        assert_eq!(seen(&drawn.bytes, 0.0, 0.8), "white", "{mode}: where it went");
        assert_eq!(seen(&drawn.bytes, 0.0, 0.6), "nothing", "{mode}: where it was");
        assert_eq!(seen(&drawn.bytes, 0.0, 0.4), "red", "{mode}: the next line stays");
    });
}
