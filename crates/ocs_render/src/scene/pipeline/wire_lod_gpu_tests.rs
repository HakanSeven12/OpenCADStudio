//! A base wire arena's level of detail draws a fraction of the arena's
//! instances, with the arena's constants; an object edited since is drawn
//! from the arena until the level is built again. Run alone:
//! `cargo test -p ocs_render --lib wire_lod_gpu -- --ignored --test-threads=1`.

use super::wire_arena::PersistentWireArena;
use super::wire_gpu::WireConst;
use super::wire_lod::{view_step, LevelPool};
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
    arena.request_levels(step, wires, pool, device, queue);
    let started = std::time::Instant::now();
    loop {
        let built = pool.take_built();
        if !built.is_empty() {
            for (id, level) in built {
                assert!(
                    matches!(
                        arena.install_level(id, level),
                        super::wire_arena::Installed::Done
                    ),
                    "built for this arena"
                );
            }
            return;
        }
        assert!(started.elapsed().as_secs() < 30, "the level lands");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
#[ignore = "requires a GPU adapter"]
fn a_dense_arena_draws_its_level_with_the_arenas_constants() {
    let (device, queue) = device();
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let layout = WireConst::bind_group_layout(&device);
    let wires = std::sync::Arc::new(dense_circles(0.0));
    let refs: Vec<&WireModel> = wires.iter().collect();
    let depths = rustc_hash::FxHashMap::default();
    let mut arena =
        PersistentWireArena::build(&device, &queue, &refs, &depths, Some(&layout), false).unwrap();
    let (view_rot, eye) = view();
    let step = view_step(view_rot, [800, 600]).expect("a parallel view");
    let full = arena.wire_gpus_visible(view_rot, eye, 800, 600, None);
    assert_eq!(
        arena.lod_mark(Some(step)),
        0,
        "no level yet: the full detail"
    );
    let pool = LevelPool::default();
    build_levels(&mut arena, &wires, step, &pool, &device, &queue);
    assert_ne!(arena.lod_mark(Some(step)), 0, "the level is drawn");
    let level = arena.wire_gpus_visible_lod(Some(step), view_rot, eye, 800, 600, None);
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
    assert_eq!(arena.lod_mark(Some(step + 1)), 0);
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
    let depths: rustc_hash::FxHashMap<u64, [f32; 2]> = (0..300u64)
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
    let before = arena.wire_gpus_visible_lod(Some(step), view_rot, eye, 800, 600, None);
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
        &[(handle, crate::scene::ChangeKind::Modified)],
        &runs,
        false,
        false,
        &depths,
        &mut None,
    ));
    let after = arena.wire_gpus_visible_lod(Some(step), view_rot, eye, 800, 600, None);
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
    let hiding = arena.wire_gpus_visible_lod(Some(step), view_rot, eye, 800, 600, Some(&frozen));
    assert_eq!(
        instances(&hiding),
        instances(&after) - 512 - arena.level_range(document::Handle::new(1007)).unwrap().2 as u64,
        "the frozen circles are left out"
    );
    assert!(level_buffers(&after, &full) > 0, "the rest from the level");
    // At rest the level is built again and stands for every object.
    build_levels(&mut arena, &wires, step, &pool, &device, &queue);
    let rebuilt = arena.wire_gpus_visible_lod(Some(step), view_rot, eye, 800, 600, None);
    assert!(rebuilt
        .iter()
        .all(|gpu| gpu.instance_buffer != full[0].instance_buffer));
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
