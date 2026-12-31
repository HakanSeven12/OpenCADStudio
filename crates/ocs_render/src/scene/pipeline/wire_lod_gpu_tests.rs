//! A base wire arena's level of detail draws a fraction of the arena's
//! instances, with the arena's constants; an object edited since is drawn
//! from the arena until the level is built again. Run alone:
//! `cargo test -p ocs_render --lib wire_lod_gpu -- --ignored --test-threads=1`.

use super::wire_arena::{ArenaPatch, PersistentWireArena};
use super::wire_gpu::WireConst;
use super::wire_lod::{view_step, LevelPool, Now};
use crate::scene::model::wire_model::WireModel;
use iced::futures::executor::block_on;
use iced::wgpu;

fn device() -> (wgpu::Device, wgpu::Queue) {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&Default::default())).expect("GPU adapter");
    block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .expect("GPU device")
}

/// 300 circles of radius 10 in 512 segments each, one object apiece: 153,600
/// instances, a fraction of a pixel each in a view of the whole.
fn dense_circles(shift: f64) -> Vec<WireModel> {
    (0..300)
        .map(|k| {
            let center = [(k % 20) as f64 * 25.0 + shift, (k / 20) as f64 * 25.0];
            let points = (0..=512)
                .map(|i| {
                    let a = i as f64 / 512.0 * std::f64::consts::TAU;
                    [center[0] + 10.0 * a.cos(), center[1] + 10.0 * a.sin(), 0.0]
                })
                .collect();
            WireModel::solid_f64((1000 + k).to_string(), points, [1.0; 4], false)
        })
        .collect()
}

/// The whole of the circles on 800 x 600 px.
fn view() -> (glam::Mat4, glam::DVec3) {
    let mut cam = crate::scene::view::camera::Camera::default();
    cam.target = glam::DVec3::new(240.0, 180.0, 0.0);
    cam.distance = (250.0 / (cam.fov_y * 0.5).tan() as f64) as f32;
    let bounds = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(800.0, 600.0));
    (cam.view_proj_rte(bounds), cam.eye())
}

/// The frame these views are drawn in.
const NOW: Now = Now { frame: 10, ms: 0 };

fn instances(gpus: &[super::WireGpu]) -> u64 {
    gpus.iter().map(|gpu| u64::from(gpu.instance_count)).sum()
}

/// Build the levels `arena` asks `pool` for and install them.
fn build_levels(
    arena: &mut PersistentWireArena,
    wires: &std::sync::Arc<Vec<WireModel>>,
    step: i32,
    pool: &LevelPool,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
) {
    arena.request_levels(step, wires, pool, device, queue, NOW);
    for (id, level) in landed(pool) {
        install(arena, id, level, queue);
    }
}

/// The levels `pool` builds, once they land.
fn landed(pool: &LevelPool) -> Vec<(u64, super::wire_lod::WireLevel)> {
    let started = std::time::Instant::now();
    loop {
        let built = pool.take_built();
        if !built.is_empty() {
            return built;
        }
        assert!(started.elapsed().as_secs() < 30, "the level lands");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

fn install(
    arena: &mut PersistentWireArena,
    id: u64,
    level: super::wire_lod::WireLevel,
    queue: &wgpu::Queue,
) {
    assert!(
        matches!(
            arena.install_level(id, level, queue, NOW),
            super::wire_arena::Installed::Done
        ),
        "built for this arena"
    );
}

#[test]
#[ignore = "requires a GPU adapter"]
fn a_dense_arena_draws_its_level_with_the_arenas_constants() {
    let (device, queue) = device();
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let layout = WireConst::bind_group_layout(&device);
    let wires = std::sync::Arc::new(dense_circles(0.0));
    let refs: Vec<&WireModel> = wires.iter().collect();
    let depths = crate::scene::slot_table::DrawDepthMap::default();
    let mut arena =
        PersistentWireArena::build(&device, &queue, &refs, &depths, Some(&layout), false).unwrap();
    let (view_rot, eye) = view();
    let step = view_step(view_rot, [800, 600]).expect("a parallel view");
    let full = arena.wire_gpus_visible(view_rot, eye, 800, 600, None);
    assert_eq!(
        arena.lod_mark(Some(step), NOW),
        0,
        "no level yet: the full detail"
    );
    let pool = LevelPool::default();
    build_levels(&mut arena, &wires, step, &pool, &device, &queue);
    assert_ne!(arena.lod_mark(Some(step), NOW), 0, "the level is drawn");
    let level = arena.wire_gpus_visible_lod(Some(step), NOW, view_rot, eye, 800, 600, None);
    assert!(
        instances(&level) * 10 < instances(&full),
        "{} instances of {}",
        instances(&level),
        instances(&full)
    );
    let constants = full[0].const_bind_group.as_ref().unwrap();
    for gpu in &level {
        assert!(
            std::sync::Arc::ptr_eq(gpu.const_bind_group.as_ref().unwrap(), constants),
            "the level draws with the arena's constants"
        );
    }
    // A finer view than the level draws the full detail.
    assert_eq!(arena.lod_mark(Some(step + 1), NOW), 0);
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    assert!(
        block_on(validation.pop()).is_none(),
        "GPU validation failed"
    );
}

#[test]
#[ignore = "requires a GPU adapter"]
fn an_edited_object_is_drawn_from_the_arena_until_its_level_is_built_again() {
    let (device, queue) = device();
    let layout = WireConst::bind_group_layout(&device);
    let mut wires = std::sync::Arc::new(dense_circles(0.0));
    let refs: Vec<&WireModel> = wires.iter().collect();
    // Each object has its place in the draw order: drawn from the level or
    // from the arena, the circles keep their order by depth.
    let depths: crate::scene::slot_table::DrawDepthMap = (0..300u64)
        .map(|k| (1000 + k, [k as f32 * 1e-4, 0.0]))
        .collect();
    let mut arena =
        PersistentWireArena::build(&device, &queue, &refs, &depths, Some(&layout), false).unwrap();
    let (view_rot, eye) = view();
    let step = view_step(view_rot, [800, 600]).unwrap();
    let pool = LevelPool::default();
    build_levels(&mut arena, &wires, step, &pool, &device, &queue);
    let level_buffers = |gpus: &[super::WireGpu], full: &[super::WireGpu]| {
        gpus.iter()
            .filter(|gpu| gpu.instance_buffer != full[0].instance_buffer)
            .count()
    };
    let full = arena.wire_gpus_visible(view_rot, eye, 800, 600, None);
    let before = arena.wire_gpus_visible_lod(Some(step), NOW, view_rot, eye, 800, 600, None);
    assert!(before
        .iter()
        .all(|gpu| gpu.instance_buffer != full[0].instance_buffer));
    // Move one circle: same segment count, new geometry, patched in place.
    let moved = dense_circles(3.0).swap_remove(5);
    std::sync::Arc::make_mut(&mut wires)[5] = moved;
    let handle = document::Handle::new(1005);
    let (old_buffer, old_start, old_len) = arena.level_range(handle).expect("in the level");
    let runs: rustc_hash::FxHashMap<document::Handle, Vec<&WireModel>> =
        [(handle, vec![&wires[5]])].into_iter().collect();
    assert!(arena.patch(
        &queue,
        ArenaPatch {
            changes: &[(handle, crate::scene::ChangeKind::Modified)],
            runs: &runs,
            new_handles_are_suffix: false,
            preserve_hidden: false,
            depth_map: &depths,
        },
        &mut None,
    ));
    let after = arena.wire_gpus_visible_lod(Some(step), NOW, view_rot, eye, 800, 600, None);
    let from_arena: u64 = after
        .iter()
        .filter(|gpu| gpu.instance_buffer == full[0].instance_buffer)
        .map(|gpu| u64::from(gpu.instance_count))
        .sum();
    assert_eq!(
        from_arena, 512,
        "the moved circle is drawn from the arena, in full"
    );
    // Its old shape is blanked in the level: a gap the cull closes across
    // it draws nothing.
    assert!(arena.level_range(handle).is_none());
    let blank = read(&device, &queue, &old_buffer, old_start, old_len);
    assert!(
        blank.iter().all(|&byte| byte == 0),
        "the old instances are blank"
    );
    // A view freezing the moved circle's layer and another circle's shows
    // neither, from the level or from the arena.
    let frozen: rustc_hash::FxHashSet<document::Handle> =
        [handle, document::Handle::new(1007)].into_iter().collect();
    let hiding =
        arena.wire_gpus_visible_lod(Some(step), NOW, view_rot, eye, 800, 600, Some(&frozen));
    assert_eq!(
        instances(&hiding),
        instances(&after) - 512 - arena.level_range(document::Handle::new(1007)).unwrap().2 as u64,
        "the frozen circles are left out"
    );
    assert!(level_buffers(&after, &full) > 0, "the rest from the level");
    // At rest the level is built again and stands for every object.
    build_levels(&mut arena, &wires, step, &pool, &device, &queue);
    let rebuilt = arena.wire_gpus_visible_lod(Some(step), NOW, view_rot, eye, 800, 600, None);
    assert!(rebuilt
        .iter()
        .all(|gpu| gpu.instance_buffer != full[0].instance_buffer));
}

#[test]
#[ignore = "requires a GPU adapter"]
fn a_level_built_before_an_edit_blanks_what_the_edit_changed() {
    let (device, queue) = device();
    let layout = WireConst::bind_group_layout(&device);
    let mut wires = std::sync::Arc::new(dense_circles(0.0));
    let refs: Vec<&WireModel> = wires.iter().collect();
    let depths: crate::scene::slot_table::DrawDepthMap = (0..300u64)
        .map(|k| (1000 + k, [k as f32 * 1e-4, 0.0]))
        .collect();
    let mut arena =
        PersistentWireArena::build(&device, &queue, &refs, &depths, Some(&layout), false).unwrap();
    let (view_rot, eye) = view();
    let step = view_step(view_rot, [800, 600]).unwrap();
    let pool = LevelPool::default();
    // The level is built from the arena as it is...
    arena.request_levels(step, &wires, &pool, &device, &queue, NOW);
    let built = landed(&pool);
    // ...and a circle moves before the level is installed.
    let handle = document::Handle::new(1005);
    let (level_buffer, old) = {
        let level = &built[0].1;
        let kept = level.slabs.get(&handle).expect("in the level");
        (level.inst_buf.clone(), (kept.inst_off, kept.inst_len))
    };
    let moved = dense_circles(3.0).swap_remove(5);
    std::sync::Arc::make_mut(&mut wires)[5] = moved;
    let runs: rustc_hash::FxHashMap<document::Handle, Vec<&WireModel>> =
        [(handle, vec![&wires[5]])].into_iter().collect();
    assert!(arena.patch(
        &queue,
        ArenaPatch {
            changes: &[(handle, crate::scene::ChangeKind::Modified)],
            runs: &runs,
            new_handles_are_suffix: false,
            preserve_hidden: false,
            depth_map: &depths,
        },
        &mut None,
    ));
    for (id, level) in built {
        install(&mut arena, id, level, &queue);
    }
    // The moved circle's old shape is blank in the level: a gap the cull
    // closes across it draws nothing.
    assert!(arena.level_range(handle).is_none());
    let blank = read(&device, &queue, &level_buffer, old.0, old.1);
    assert!(
        blank.iter().all(|&byte| byte == 0),
        "the old instances are blank"
    );
    let full = arena.wire_gpus_visible(view_rot, eye, 800, 600, None);
    let drawn = arena.wire_gpus_visible_lod(Some(step), NOW, view_rot, eye, 800, 600, None);
    let from_arena: u64 = drawn
        .iter()
        .filter(|gpu| gpu.instance_buffer == full[0].instance_buffer)
        .map(|gpu| u64::from(gpu.instance_count))
        .sum();
    assert_eq!(from_arena, 512, "the moved circle is drawn from the arena");
}

#[test]
#[ignore = "requires a GPU adapter"]
fn a_level_asked_for_before_an_edit_lets_the_wires_go() {
    let (device, queue) = device();
    let wires = std::sync::Arc::new(dense_circles(0.0));
    let other = std::sync::Arc::new(dense_circles(1.0));
    let build = |asked: u64| {
        super::wire_lod::build_base_level_for_test(
            0,
            0,
            &std::sync::Arc::downgrade(&wires),
            &[],
            0,
            asked,
            &device,
            &queue,
        )
    };
    // A patch of another set leaves the job alone: it gathers (nothing to
    // keep here, so it turns the level down).
    let asked = super::wire_lod::let_go_count_of(&wires);
    super::wire_lod::let_go_wires(&other);
    assert!(matches!(
        build(asked),
        Err(super::wire_lod::Outcome::TooMuch)
    ));
    // A patch of its own set before the job gathers: it gathers nothing.
    super::wire_lod::let_go_wires(&wires);
    assert!(matches!(
        build(asked),
        Err(super::wire_lod::Outcome::Dropped)
    ));
    assert_eq!(
        std::sync::Arc::strong_count(&wires),
        1,
        "the set has no other owner"
    );
}

#[test]
#[ignore = "requires a GPU adapter"]
fn a_level_built_before_an_object_moved_and_went_draws_none_of_it() {
    let (device, queue) = device();
    let layout = WireConst::bind_group_layout(&device);
    let mut wires = std::sync::Arc::new(dense_circles(0.0));
    let refs: Vec<&WireModel> = wires.iter().collect();
    let depths: crate::scene::slot_table::DrawDepthMap = (0..300u64)
        .map(|k| (1000 + k, [k as f32 * 1e-4, 0.0]))
        .collect();
    let mut arena =
        PersistentWireArena::build(&device, &queue, &refs, &depths, Some(&layout), false).unwrap();
    let (view_rot, _) = view();
    let step = view_step(view_rot, [800, 600]).unwrap();
    let pool = LevelPool::default();
    arena.request_levels(step, &wires, &pool, &device, &queue, NOW);
    let built = landed(&pool);
    let handle = document::Handle::new(1005);
    let (level_buffer, old) = {
        let level = &built[0].1;
        let kept = level.slabs.get(&handle).expect("in the level");
        (level.inst_buf.clone(), (kept.inst_off, kept.inst_len))
    };
    // Before the level is installed, circle 5 gets more segments (it moves
    // to the arena's tail, its old constant slots left as they were)...
    let center = [5.0 * 25.0, 0.0];
    let points = (0..=600)
        .map(|i| {
            let a = i as f64 / 600.0 * std::f64::consts::TAU;
            [center[0] + 10.0 * a.cos(), center[1] + 10.0 * a.sin(), 0.0]
        })
        .collect();
    std::sync::Arc::make_mut(&mut wires)[5] =
        WireModel::solid_f64("1005".to_string(), points, [1.0; 4], false);
    let runs: rustc_hash::FxHashMap<document::Handle, Vec<&WireModel>> =
        [(handle, vec![&wires[5]])].into_iter().collect();
    assert!(arena.patch(
        &queue,
        ArenaPatch {
            changes: &[(handle, crate::scene::ChangeKind::Modified)],
            runs: &runs,
            new_handles_are_suffix: false,
            preserve_hidden: false,
            depth_map: &depths,
        },
        &mut None,
    ));
    // ...and is erased.
    let none: rustc_hash::FxHashMap<document::Handle, Vec<&WireModel>> = Default::default();
    assert!(arena.patch(
        &queue,
        ArenaPatch {
            changes: &[(handle, crate::scene::ChangeKind::Removed)],
            runs: &none,
            new_handles_are_suffix: false,
            preserve_hidden: false,
            depth_map: &depths,
        },
        &mut None,
    ));
    for (id, level) in built {
        install(&mut arena, id, level, &queue);
    }
    assert!(arena.level_range(handle).is_none());
    let blank = read(&device, &queue, &level_buffer, old.0, old.1);
    assert!(
        blank.iter().all(|&byte| byte == 0),
        "the erased circle's old instances are blank"
    );
}

#[test]
#[ignore = "requires a GPU adapter"]
fn a_block_arena_keeps_its_levels_while_a_view_draws_them() {
    use super::wire_gpu::{BlockGeometryRecords, BlockWireVertex};
    use super::wire_lod::{BlockArenaLod, BlockLodBatch, Thin, IDLE_MS};
    let (device, queue) = device();
    let pipeline = super::Pipeline::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
    let Some(layout) = pipeline.block_lod_layout() else {
        // Packed block wires have no levels.
        return;
    };
    // 160 circles of 512 segments in one definition: worth a level.
    let split = |p: [f64; 3]| {
        let high = p.map(|v| v as f32);
        let low = [0, 1, 2].map(|i| (p[i] - f64::from(high[i])) as f32);
        (high, low)
    };
    let mut records = Vec::new();
    for k in 0..160 {
        let center = [(k % 16) as f64 * 25.0, (k / 16) as f64 * 25.0];
        let point = |i: usize| {
            let a = i as f64 / 512.0 * std::f64::consts::TAU;
            [center[0] + 10.0 * a.cos(), center[1] + 10.0 * a.sin(), 0.0]
        };
        for i in 0..512 {
            let (pos_a, pos_a_low) = split(point(i));
            let (pos_b, pos_b_low) = split(point(i + 1));
            records.push(BlockWireVertex {
                pos_a,
                pos_a_low,
                pos_b,
                pos_b_low,
                distances: [0.0; 2],
                taper_ratio: [0; 2],
                rank: k as f32,
            });
        }
    }
    let segments = records.len();
    let consts = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("block consts"),
        size: 4096,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    let lod = BlockArenaLod::new(
        vec![BlockLodBatch {
            parts: vec![(
                std::sync::Arc::new(BlockGeometryRecords {
                    constant: bytemuck::Zeroable::zeroed(),
                    records,
                }),
                0..segments,
            )],
            segments,
            thin: Some(Thin::Solid),
        }],
        consts,
        None,
    )
    .expect("worth a level");
    let at = |frame: u64| Now {
        frame,
        ms: frame * 16,
    };
    let none = rustc_hash::FxHashSet::default();
    for step in [-3, -2, -1] {
        lod.land_for_test(step, &device, &queue, layout);
    }
    // Placed by the next frame that draws the arena; three views draw a
    // level each.
    let mut ids = Vec::new();
    for step in [-3, -2, -1] {
        let level = lod.chosen(step, at(10)).expect("placed");
        assert_eq!(level.step, step);
        ids.push(level.id);
    }
    // A fourth step lands while the three are drawn: no room for it.
    lod.land_for_test(0, &device, &queue, layout);
    assert!(lod.chosen(0, at(11)).is_none(), "no room for a fourth");
    assert_eq!(lod.kept_steps(), vec![-3, -2, -1]);
    // The views move on to step -1: the others go once idle, never the one
    // drawn, nor one a slot keeping its frame shows (another window, say).
    for frame in 12..15 {
        lod.chosen(-1, at(frame));
    }
    assert!(!lod.shed(at(15), IDLE_MS, &none), "not idle long enough");
    let later = Now {
        frame: 16,
        ms: at(10).ms + IDLE_MS,
    };
    lod.chosen(-1, later);
    let shown_elsewhere: rustc_hash::FxHashSet<u64> = [ids[0]].into_iter().collect();
    assert!(lod.shed(later, IDLE_MS, &shown_elsewhere));
    assert_eq!(lod.kept_steps(), vec![-3, -1]);
    // Under memory pressure, off the screen goes, wherever it is shown.
    assert!(lod.shed(later, 0, &none));
    assert_eq!(lod.kept_steps(), vec![-1]);
    // A window left alone for an hour: the level it shows stays.
    let back = Now {
        frame: 17,
        ms: later.ms + 3_600_000,
    };
    assert!(!lod.shed(back, IDLE_MS, &none));
    assert_eq!(lod.kept_steps(), vec![-1]);
    // A level put out to make room is told, so that slots holding it let it
    // go: two more steps fill the arena, a third replaces one off the
    // screen.
    for (step, frame) in [(-3, 18), (-2, 19)] {
        lod.land_for_test(step, &device, &queue, layout);
        assert!(lod.chosen(step, at(frame)).is_some());
        lod.shed(at(frame), IDLE_MS, &none);
    }
    lod.land_for_test(0, &device, &queue, layout);
    assert!(lod.chosen(0, at(30)).is_some(), "room made");
    assert!(lod.shed(at(30), IDLE_MS, &none), "one was put out");
    assert!(!lod.shed(at(30), IDLE_MS, &none), "told once");
}

#[test]
#[ignore = "requires a GPU adapter"]
fn a_slot_drawing_a_whole_upload_keeps_it_when_levels_go() {
    let (device, queue) = device();
    let mut slot = super::Pipeline::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("upload"),
        size: 64,
        usage: wgpu::BufferUsages::VERTEX,
        mapped_at_creation: false,
    });
    let upload = std::sync::Arc::new(vec![super::WireGpu {
        instance_buffer: buffer,
        first_instance: 0,
        instance_count: 1,
        is_3d_mesh_edge: false,
        const_bind_group: None,
        const_buffer: None,
    }]);
    // A whole upload of the content, with no arena to cull it again.
    slot.gpu_wires = std::sync::Arc::clone(&upload);
    assert_eq!(slot.wire_arena_id, u64::MAX);
    slot.forget_level_ranges();
    assert!(std::sync::Arc::ptr_eq(&slot.gpu_wires, &upload), "kept");
    // A slot drawing a borrowed arena culls it again: its ranges go.
    slot.wire_borrowed = true;
    slot.forget_level_ranges();
    assert!(slot.gpu_wires.is_empty());
}

/// `len` instances of `buffer` from `start`, read back.
fn read(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    buffer: &wgpu::Buffer,
    start: u32,
    len: u32,
) -> Vec<u8> {
    let size = u64::from(len) * 64;
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("level readback"),
        size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_buffer_to_buffer(buffer, u64::from(start) * 64, &readback, 0, size);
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
