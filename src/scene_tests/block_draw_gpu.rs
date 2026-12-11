//! Copies of a block through the real block-wire pipelines, storage and
//! packed: the lines of one definition that share their copies, their look
//! and their draw order are drawn together, and every copy still shows.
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
    wire.render_instance = Some(RenderInstance {
        source_id: source,
        translation: [0.0, -f64::from(drop), 0.0],
    });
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

/// Two copies of a block holding two thin dashed lines of one look, the
/// second longer than the first, the second copy half the view lower.
fn dashed_copies() -> Vec<WireModel> {
    let mut wires = Vec::new();
    for copy in 0..2 {
        let drop = 0.5 * copy as f32;
        for (source, y, x) in [(10, 0.5, [-0.8, -0.2]), (11, 0.3, [0.1, 0.8])] {
            let mut line = copy_line(copy + 1, source, drop, y, x, WHITE);
            line.pattern_length = 0.2;
            line.pattern = [0.1, -0.1, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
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
fn ranked_copies_and_a_line_between() -> (Vec<WireModel>, rustc_hash::FxHashMap<u64, [f32; 2]>) {
    let mut wires = Vec::new();
    for (copy, insert) in [(0, 1), (1, 3)] {
        let drop = 0.5 * copy as f32;
        for (source, y, rank) in [(10, row_middle(128), 0.0), (11, row_middle(179), 1.0)] {
            let mut line = copy_line(insert, source, drop, y, [-0.8, 0.8], WHITE);
            line.depth_override = Some(rank);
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
        line.pattern_length,
        &line.pattern,
    )
    .into_iter()
    .map(|[from, to]| [to_column(a + (b - a) * from), to_column(a + (b - a) * to)])
    .collect()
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
    depths: &rustc_hash::FxHashMap<u64, [f32; 2]>,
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
) -> (Drawn, Result<usize, &'static str>) {
    use crate::scene::{ChangeKind, WireGpuPatch};
    use document::Handle;
    use std::sync::Arc;
    let (mut pipeline, bounds) = viewport(device, queue);
    let depths = rustc_hash::FxHashMap::default();
    let mut placements = Vec::new();
    for wire in wires {
        wire_gpu::push_block_refs(wire, &mut placements);
    }
    let mut block_geometry = wire_gpu::BlockGeometryCache::default();
    let (blocks, tracking) = pipeline.upload_block_wires_tracked(
        device,
        queue,
        &placements,
        &depths,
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
    let patched = pipeline.patch_analytic_in_place(queue, &patch, &depths, 0);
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
fn copies_whose_lines_share_a_draw_all_move_in_place() {
    on_both_modes(|device, queue, mode| {
        let (drawn, patched) = draw_and_move_in_place(
            device,
            queue,
            &three_copies_of_one_reference(0.0),
            &three_copies_of_one_reference(0.1),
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
