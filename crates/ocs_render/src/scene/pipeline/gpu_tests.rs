use super::*;
use crate::scene::model::{mesh_model::MeshLodSet, mesh_model::MeshModel, wire_model::WireModel};
use document::{types::Transform, Handle};
use iced::futures::executor::block_on;

#[test]
#[ignore = "requires a GPU adapter"]
fn the_adapter_is_reported_once_per_device() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("GPU adapter");
    let (device, _queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .expect("GPU device");
    let mut seen = 0;
    // Drain whatever an earlier test on this process recorded.
    let _ = gpu_status_if_changed(&mut seen);

    record_gpu_adapter(&device);
    let info = adapter.get_info();
    let status = gpu_status_if_changed(&mut seen).expect("a new device moves the verdict");
    let reported = match &status {
        GpuStatus::Hardware(reported) | GpuStatus::Software(reported) => reported,
        other => panic!("a device must yield an adapter verdict, got {other:?}"),
    };
    assert_eq!(reported.name, info.name);
    assert_eq!(reported.backend, info.backend);
    assert_eq!(reported.device_type, info.device_type);
    assert_eq!(
        matches!(status, GpuStatus::Software(_)),
        info.device_type == wgpu::DeviceType::Cpu,
        "{status:?}"
    );
    assert!(
        gpu_status_if_changed(&mut seen).is_none(),
        "nothing changed, so the per-message check must stay silent"
    );
    assert_eq!(gpu_status(), status);
}

#[test]
#[ignore = "requires a GPU adapter"]
fn block_edits_preserve_cache_coordinates_and_arena_partition() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("GPU adapter");
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .expect("GPU device");
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut pipeline = Pipeline::new(&device, &queue, wgpu::TextureFormat::Bgra8UnormSrgb);
    // Definition geometry is shared across viewport slots, so it lives on the
    // MultiPipeline; a single-slot test supplies its own.
    let mut block_geometry = wire_gpu::BlockGeometryCache::default();
    let block = |handle: u64, x: f64| WireModel {
        name: handle.to_string().into(),
        render_instance: Some(crate::scene::model::instance_model::RenderInstance {
            source_id: 1,
            translation: [x, 0.0, 0.0],
        }),
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points: vec![[x as f32, 0.0, 0.0], [x as f32 + 1.0, 0.0, 0.0]],
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let first = block(1, 10.0);
    let second = block(2, 20.0);
    let depth = rustc_hash::FxHashMap::from_iter([(1, [0.1, 0.01]), (2, [0.2, 0.01])]);
    let original = pipeline.upload_block_wires(
        &device,
        &queue,
        &[(&first).into(), (&second).into()],
        &depth,
        &mut block_geometry,
    );
    let unchanged = pipeline.upload_block_wires(
        &device,
        &queue,
        &[(&first).into(), (&second).into()],
        &depth,
        &mut block_geometry,
    );
    assert_eq!(original[0].geometry_id(), unchanged[0].geometry_id());
    assert_eq!(original[0].instance_count, 2);

    let removed = pipeline.upload_block_wires(
        &device,
        &queue,
        &[(&second).into()],
        &depth,
        &mut block_geometry,
    );
    assert_ne!(
        original[0].geometry_id(),
        removed[0].geometry_id(),
        "removing the base instance must replace vertices baked at its old position"
    );
    let moved = block(2, 30.0);
    let moved_gpu = pipeline.upload_block_wires(
        &device,
        &queue,
        &[(&moved).into()],
        &depth,
        &mut block_geometry,
    );
    assert_ne!(removed[0].geometry_id(), moved_gpu[0].geometry_id());
    let restored = pipeline.upload_block_wires(
        &device,
        &queue,
        &[(&first).into(), (&second).into()],
        &depth,
        &mut block_geometry,
    );
    assert_ne!(moved_gpu[0].geometry_id(), restored[0].geometry_id());
    assert_eq!(restored[0].instance_count, 2);
    assert_eq!(block_geometry.len(), 1, "discard obsolete geometry");

    let line = WireModel {
        render_instance: None,
        aabb: [10.0, 0.0, 11.0, 0.0],
        ..first.clone()
    };
    let changed = [second];
    let (regular, _) = wire_arena::split_wires(&changed);
    let runs = rustc_hash::FxHashMap::from_iter([(Handle::new(2), regular)]);
    for layout in [pipeline.wire_const_bgl.as_ref(), None] {
        let mut arena = wire_arena::PersistentWireArena::build(
            &device,
            &queue,
            &[&line],
            &depth,
            layout,
            false,
        )
        .unwrap();
        assert!(arena.patch(
            &queue,
            &[(Handle::new(2), crate::scene::ChangeKind::Added)],
            &runs,
            true,
            false,
            &depth,
            &mut None,
        ));
        assert_eq!(
            arena
                .wire_gpus()
                .iter()
                .map(|gpu| gpu.instance_count)
                .sum::<u32>(),
            1,
            "the block must not also enter the regular arena"
        );

        let projection = glam::camera::rh::proj::directx::orthographic(-50.0, 50.0, -50.0, 50.0, 0.1, 1000.0);
        let eye = glam::DVec3::new(0.0, 0.0, 100.0);
        let view = wire_arena::WireCullView::new(projection, eye, 800, 800);
        assert_eq!(arena.wire_gpus_visible(projection, eye, 800, 800, None).len(), 1);
        for (x, reuse_expected, visible) in [
            (12.0, true, true),
            (1000.0, false, false),
            (1001.0, true, false),
            (10.0, false, true),
        ] {
            let moved = WireModel {
                aabb: [x, 0.0, x + 1.0, 0.0],
                geom: std::sync::Arc::new(crate::scene::WireGeom {
                    points: vec![[x, 0.0, 0.0], [x + 1.0, 0.0, 0.0]],
                    ..crate::scene::WireGeom::default()
                }),
                ..line.clone()
            };
            let runs = rustc_hash::FxHashMap::from_iter([(Handle::new(1), vec![&moved])]);
            let mut reuse = Some(view);
            assert!(arena.patch(
                &queue,
                &[(Handle::new(1), crate::scene::ChangeKind::Modified)],
                &runs,
                true,
                false,
                &depth,
                &mut reuse,
            ));
            assert_eq!(reuse.is_some(), reuse_expected);
            assert_eq!(
                arena.wire_gpus_visible(projection, eye, 800, 800, None).len(),
                usize::from(visible),
            );
        }
    }
    queue.submit([]);
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    assert!(
        block_on(validation.pop()).is_none(),
        "GPU validation failed"
    );
}

/// Slabs rewritten side by side reach the arena as one write. A patch left
/// with a write per object costs more than building the arena again, and says
/// so instead of making them.
#[test]
#[ignore = "requires a GPU adapter"]
fn a_wire_patch_of_many_scattered_objects_asks_for_the_rebuild() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("GPU adapter");
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .expect("GPU device");
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let pipeline = Pipeline::new(&device, &queue, wgpu::TextureFormat::Bgra8UnormSrgb);

    const LINES: u64 = 4096;
    let lines_at = |shift: f32| -> Vec<WireModel> {
        (1..=LINES)
            .map(|handle| {
                let y = handle as f32 + shift;
                WireModel::solid(
                    handle.to_string(),
                    vec![[0.0, y, 0.0], [1.0, y, 0.0]],
                    [1.0; 4],
                    false,
                )
            })
            .collect()
    };
    let (drawn, moved) = (lines_at(0.0), lines_at(0.5));
    let drawn: Vec<&WireModel> = drawn.iter().collect();
    let depth = rustc_hash::FxHashMap::default();
    for layout in [pipeline.wire_const_bgl.as_ref(), None] {
        // Move every `step`-th line of a freshly built arena.
        let patch = |step: usize| {
            let mut arena = wire_arena::PersistentWireArena::build(
                &device, &queue, &drawn, &depth, layout, false,
            )
            .unwrap();
            let changes: Vec<_> = (1..=LINES)
                .step_by(step)
                .map(|handle| (Handle::new(handle), crate::scene::ChangeKind::Modified))
                .collect();
            let runs = changes
                .iter()
                .map(|(handle, _)| (*handle, vec![&moved[handle.value() as usize - 1]]))
                .collect();
            arena.patch(&queue, &changes, &runs, true, false, &depth, &mut None)
        };
        assert!(patch(1), "every slab, side by side, is one write");
        assert!(patch(64), "64 writes are not worth a rebuild");
        assert!(!patch(2), "2,048 writes cost more than these 4,096 lines");
    }
    queue.submit([]);
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    assert!(
        block_on(validation.pop()).is_none(),
        "GPU validation failed"
    );
}

// OCS_GPU_CHUNK_MIB=1 cargo test --lib bounded_gpu_uploads -- --ignored --nocapture
#[test]
#[ignore = "requires a GPU adapter and OCS_GPU_CHUNK_MIB=1"]
fn bounded_gpu_uploads_preserve_geometry_and_instancing() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("GPU adapter");
    eprintln!("GPU regression adapter: {:?}", adapter.get_info());
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .expect("GPU device");
    let budget = gpu_budget::buffer_budget(&device) as u64;
    assert_eq!(budget, 1024 * 1024, "run with OCS_GPU_CHUNK_MIB=1");
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let pipeline = Pipeline::new(&device, &queue, wgpu::TextureFormat::Bgra8UnormSrgb);

    let line = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let count = gpu_budget::max_storage_elements::<wire_gpu::WireConst>(&device) + 2;
    let wires = vec![line; count];
    for bgl in [pipeline.wire_const_bgl.as_ref(), None] {
        let chunks =
            wire_gpu::WireGpu::from_run(&device, &queue, &wires, &Default::default(), false, bgl);
        assert!(chunks.len() > 1);
        assert_eq!(
            chunks
                .iter()
                .map(|chunk| chunk.instance_count as usize)
                .sum::<usize>(),
            count
        );
        assert!(chunks
            .iter()
            .all(|chunk| chunk.instance_buffer.size() <= budget));
    }
    let segments = gpu_budget::max_elements::<wire_gpu::WireInstance>(&device) + 1;
    let dense = WireModel {
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points: (0..=segments).map(|i| [i as f32, 0.0, 0.0]).collect(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let chunks = wire_gpu::WireGpu::from_run(
        &device,
        &queue,
        &[dense],
        &Default::default(),
        false,
        pipeline.wire_const_bgl.as_ref(),
    );
    assert!(chunks.len() > 1);
    assert_eq!(
        chunks
            .iter()
            .map(|chunk| chunk.instance_count as usize)
            .sum::<usize>(),
        segments
    );
    assert!(chunks
        .iter()
        .all(|chunk| chunk.instance_buffer.size() <= budget));

    let vertices = vec![
        bytemuck::Zeroable::zeroed();
        gpu_budget::max_elements_grouped::<text_gpu::TextVertex>(&device, 6) + 6
    ];
    let text = text_gpu::upload_vertices(&device, &queue, &vertices);
    assert_eq!(text.len(), 2);
    assert_eq!(
        text.iter()
            .map(|chunk| chunk.vertex_count as usize)
            .sum::<usize>(),
        vertices.len()
    );
    assert!(text
        .iter()
        .all(|chunk| chunk.vertex_count % 6 == 0 && chunk.vertex_buffer.size() <= budget));

    let source = |triangles: usize| {
        let mut set = MeshLodSet::from_single(MeshModel {
            name: "7".to_owned(),
            verts: (0..triangles)
                .flat_map(|_| [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]])
                .collect(),
            verts_low: Vec::new(),
            normals: Vec::new(),
            indices: (0..triangles as u32 * 3).collect(),
            triangle_material_handles: Vec::new(),
            triangle_colors: Vec::new(),
            color: [1.0; 4],
            selected: false,
        });
        set.prepare_instance_source(Handle::new(7));
        set.lods.clear();
        set.instance_transform = Some(Transform::identity());
        set.instance_handle = Some(Handle::new(101));
        set
    };
    let triangles = gpu_budget::max_elements::<mesh_gpu::MeshVertex>(&device) / 3 + 1;
    let first = source(triangles);
    let mut second = first.clone();
    second.instance_handle = Some(Handle::new(102));
    let (mesh, total) = mesh_gpu::build_mesh_batch(&device, &queue, &[first, second]);
    assert!(mesh.len() > 1);
    assert_eq!(total, (triangles * 2) as u64);
    assert_eq!(
        mesh.iter()
            .map(|chunk| chunk.index_count as usize / 3)
            .sum::<usize>(),
        triangles
    );
    for chunk in &mesh {
        assert_eq!(
            chunk.instance_count, 2,
            "large geometry must remain instanced"
        );
        assert_eq!(chunk.handles.len(), 2);
        assert_eq!(chunk.highlight_ranges.len(), 2);
        assert!(chunk
            .highlight_ranges
            .iter()
            .all(|range| range.index_count == chunk.index_count && range.instance_start < 2));
        for buffer in [
            &chunk.vertex_buffer,
            &chunk.index_buffer,
            &chunk.transp_index_buffer,
            &chunk.edge_vertex_buffer,
            &chunk.wire_vertex_buffer,
            &chunk.instance_buffer,
        ] {
            assert!(
                buffer.size() <= budget,
                "buffer size {} exceeds {budget}",
                buffer.size()
            );
        }
    }

    let instance_count = gpu_budget::max_elements::<mesh_gpu::MeshInstanceGpu>(&device) + 1;
    let mut repeated = vec![source(1); instance_count];
    for (index, set) in repeated.iter_mut().enumerate() {
        set.instance_handle = Some(Handle::new(1000 + index as u64));
    }
    let (mut mesh, total) = mesh_gpu::build_mesh_batch(&device, &queue, &repeated);
    assert_eq!(mesh.len(), 2);
    assert_eq!(total, instance_count as u64);
    assert_eq!(mesh[0].vertex_buffer, mesh[1].vertex_buffer);
    assert_eq!(mesh[0].index_buffer, mesh[1].index_buffer);
    // Same material and colour: one bind group, not one per chunk (#1727).
    mesh_gpu::upload_chunk_material_bind_groups(
        &device,
        &queue,
        &pipeline.mesh_material_bgl,
        &mut mesh,
    );
    assert!(mesh[0].material_bind_group.is_some());
    assert_eq!(mesh[0].material_bind_group, mesh[1].material_bind_group);
    assert_eq!(
        mesh.iter()
            .map(|chunk| chunk.instance_count as usize)
            .sum::<usize>(),
        instance_count
    );
    for chunk in &mesh {
        assert!(chunk.instance_buffer.size() <= budget);
        assert_eq!(chunk.highlight_ranges.len(), chunk.instance_count as usize);
        assert!(chunk
            .highlight_ranges
            .iter()
            .all(|range| range.instance_start < chunk.instance_count));
    }

    queue.submit([]);
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    assert!(
        block_on(validation.pop()).is_none(),
        "GPU validation failed"
    );
}

/// Placements of one solid are drawn as instances of its geometry. They take
/// its display LODs too: all at the level the largest of them needs.
#[test]
#[ignore = "requires a GPU adapter"]
fn instances_of_a_solid_draw_its_coarser_levels_when_they_are_small() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("GPU adapter");
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .expect("GPU device");
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut pipeline = Pipeline::new(&device, &queue, wgpu::TextureFormat::Bgra8UnormSrgb);

    // A sphere of radius 10, placed 400 times on a 20 x 20 grid 30 apart.
    let body = ocs_solid::model::make_sphere([0.0; 3], 10.0).unwrap();
    let mesh = crate::scene::model::solid_model::tessellate(
        &body,
        crate::scene::model::solid_model::DisplayTolerance::new(0.05),
    )
    .unwrap();
    let mut solid = MeshLodSet::from_single(MeshModel {
        name: "7".to_owned(),
        verts: mesh
            .positions
            .iter()
            .map(|p| [p[0] as f32, p[1] as f32, p[2] as f32])
            .collect(),
        verts_low: Vec::new(),
        normals: mesh
            .normals
            .iter()
            .map(|n| [n[0] as f32, n[1] as f32, n[2] as f32])
            .collect(),
        indices: mesh
            .triangles
            .iter()
            .flat_map(|t| t.map(|i| i as u32))
            .collect(),
        triangle_material_handles: Vec::new(),
        triangle_colors: Vec::new(),
        color: [1.0; 4],
        selected: false,
    });
    solid.build_display_lods();
    let levels = [1, 2].map(|level| solid.display_lod(level).expect("a level").indices.len());
    let full = solid.lods[0].indices.len();
    assert!(
        levels[1] < levels[0] && levels[0] < full,
        "{levels:?} of {full}"
    );
    solid.prepare_instance_source(Handle::new(7));
    let placements: Vec<MeshLodSet> = (0..400u32)
        .map(|index| {
            let (x, y) = (30.0 * (index % 20) as f32, 30.0 * (index / 20) as f32);
            let mut placed = solid.clone();
            placed.lods.clear();
            placed.display_lods = Default::default();
            placed.instance_transform = Some(Transform::from_translation(
                document::types::Vector3::new(x as f64, y as f64, 0.0),
            ));
            placed.instance_handle = Some(Handle::new(1000 + index as u64));
            placed.world_aabb = [x - 10.0, y - 10.0, x + 10.0, y + 10.0];
            placed.z_aabb = [-10.0, 10.0];
            placed
        })
        .collect();

    let (chunks, total) = mesh_gpu::build_mesh_batch(&device, &queue, &placements);
    assert_eq!(total, (full / 3 * 400) as u64);
    assert_eq!(chunks.len(), 1, "one chunk of 400 instances");
    let chunk = &chunks[0];
    assert_eq!(chunk.instance_count, 400);
    assert_eq!(chunk.index_count as usize, full);
    assert_eq!(chunk.lod_index_buffers.len(), 2, "both coarser levels");
    assert_eq!(
        chunk.lod_entries.len(),
        1,
        "one entry for all the triangles"
    );
    assert_eq!(
        chunk.lod_entries[0].ranges,
        [
            (0, full as u32),
            (0, levels[0] as u32),
            (0, levels[1] as u32)
        ]
    );

    // An orthographic view straight down, at `scale` pixels to the unit: a
    // sphere measures about 28 units across its box, whichever one it is.
    pipeline.gpu_mesh_batch = std::sync::Arc::new(chunks);
    let mut drawn_at = |scale: f32| {
        let half = 500.0 / scale;
        pipeline.mesh_lod_view = Some((
            glam::camera::rh::proj::directx::orthographic(-half, half, -half, half, -10_000.0, 10_000.0),
            glam::DVec3::new(285.0, 285.0, 0.0),
            [1000.0, 1000.0],
        ));
        pipeline.select_mesh_lods();
        pipeline.mesh_lod_draws.get(&0).cloned()
    };
    assert_eq!(drawn_at(0.5), Some(vec![(2, 0, levels[1] as u32)]), "14 px");
    assert_eq!(
        drawn_at(4.0),
        Some(vec![(1, 0, levels[0] as u32)]),
        "113 px"
    );
    assert_eq!(drawn_at(20.0), Some(vec![(0, 0, full as u32)]), "566 px");

    // A part keeps no level 2 when it comes out hardly smaller than level 1;
    // where level 2 is due, that part draws level 1, not every triangle.
    std::sync::Arc::get_mut(&mut pipeline.gpu_mesh_batch).expect("the only batch")[0]
        .lod_entries[0]
        .ranges[2] = (0, 0);
    let half = 500.0 / 0.5;
    pipeline.mesh_lod_view = Some((
        glam::camera::rh::proj::directx::orthographic(-half, half, -half, half, -10_000.0, 10_000.0),
        glam::DVec3::new(285.0, 285.0, 0.0),
        [1000.0, 1000.0],
    ));
    pipeline.select_mesh_lods();
    assert_eq!(
        pipeline.mesh_lod_draws.get(&0).cloned(),
        Some(vec![(1, 0, levels[0] as u32)]),
        "14 px without level 2"
    );

    queue.submit([]);
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    assert!(
        block_on(validation.pop()).is_none(),
        "GPU validation failed"
    );
}

/// The shadow map is 16 MiB and every slot used to hold one whether or not its
/// visual style enabled shadows. Now it is allocated on the transition, which
/// means the frame bind group is rebuilt while the device is watching — the one
/// path the other GPU tests never take.
#[test]
#[ignore = "requires a GPU adapter"]
fn toggling_shadows_reallocates_without_upsetting_the_device() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("GPU adapter");
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .expect("GPU device");
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut pipeline = Pipeline::new(&device, &queue, wgpu::TextureFormat::Bgra8UnormSrgb);

    assert!(
        pipeline.shadow_full.is_none(),
        "a fresh slot must not hold a shadow map"
    );
    let camera = crate::scene::view::camera::Camera::default();
    let bounds = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(64.0, 64.0));
    let with_shadows = |on: bool| {
        let mut u = Uniforms::new(&camera, bounds, false);
        u.shadow_params[0] = if on { 1.0 } else { 0.0 };
        u
    };

    // Off → on → off → on, so both transitions are exercised twice and the
    // second `on` proves the release did not leave the bind group stale.
    for expected in [true, false, true] {
        pipeline.upload_uniforms(&device, &queue, &with_shadows(expected));
        assert_eq!(
            pipeline.shadow_full.is_some(),
            expected,
            "shadow target should follow shadow_params[0]"
        );
    }
    // Releasing a cold slot gives it back and must rebuild the bind group too.
    pipeline.release_heavy_resources(&device);
    assert!(pipeline.shadow_full.is_none(), "a released slot holds none");

    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    assert!(
        block_on(validation.pop()).is_none(),
        "GPU validation failed"
    );
}

#[test]
#[ignore = "requires a GPU adapter"]
fn urgent_release_preserves_visible_panes_and_frees_cold_slots() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter =
        block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).unwrap();
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .unwrap();
    let mut pipeline = <MultiPipeline as iced::widget::shader::Pipeline>::new(
        &device,
        &queue,
        wgpu::TextureFormat::Bgra8UnormSrgb,
    );
    let first = pipeline.resolve_slots(&device, &queue, &[10])[0];
    pipeline.inners[first].slot_id = 10;
    pipeline.inners[first].ensure_depth_texture(&device, Size::new(512, 512));
    let second = pipeline.resolve_slots(&device, &queue, &[20])[0];
    pipeline.inners[second].slot_id = 20;
    pipeline.inners[second].ensure_depth_texture(&device, Size::new(512, 512));
    pipeline.release_idle_slots(&device, &[second], true);
    assert_eq!(
        pipeline.inners[first].alloc_size,
        Size::new(512, 512),
        "a sibling pane prepared immediately before this pane is still visible"
    );

    pipeline
        .frame_rendered
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let next = pipeline.resolve_slots(&device, &queue, &[20]);
    assert_eq!(
        pipeline.release_idle_slots(&device, &next, true),
        0,
        "a previous-frame pane may still be prepared later in this frame"
    );
    pipeline
        .frame_rendered
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let next = pipeline.resolve_slots(&device, &queue, &[20]);
    assert_eq!(pipeline.release_idle_slots(&device, &next, true), 1);
    assert_eq!(pipeline.inners[first].alloc_size, Size::new(0, 0));
    assert_eq!(pipeline.inners[second].alloc_size, Size::new(512, 512));
}

/// The side, in pixels, of the frames `draw_offscreen` draws.
const OFFSCREEN_SIDE: u32 = 256;

/// Prepare and draw `frame` off screen, as the headless capture does, and
/// read its pixels back (RGBA, `OFFSCREEN_SIDE` pixels square).
fn draw_offscreen(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pipeline: &mut MultiPipeline,
    frame: &crate::scene::view::render::Primitive,
) -> Vec<u8> {
    const SIDE: u32 = OFFSCREEN_SIDE;
    let extent = wgpu::Extent3d {
        width: SIDE,
        height: SIDE,
        depth_or_array_layers: 1,
    };
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("offscreen frame"),
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let bounds = iced::Rectangle::with_size(iced::Size::new(SIDE as f32, SIDE as f32));
    frame.prepare_offscreen(pipeline, device, queue, &bounds);
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let _clear = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
    }
    let clip = iced::Rectangle {
        x: 0,
        y: 0,
        width: SIDE,
        height: SIDE,
    };
    frame.render_offscreen(pipeline, &mut encoder, &view, &clip);
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("offscreen readback"),
        size: u64::from(SIDE * SIDE * 4),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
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
                bytes_per_row: Some(SIDE * 4),
                rows_per_image: Some(SIDE),
            },
        },
        extent,
    );
    queue.submit([encoder.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    readback
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            tx.send(result).unwrap();
        });
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    rx.recv().unwrap().unwrap();
    let pixels = readback.slice(..).get_mapped_range().to_vec();
    readback.unmap();
    pixels
}

/// A slot released whole (`release_heavy_resources`: the slot of a viewport
/// no frame drew for 64 frames, of any idle one under memory pressure, of a
/// closed drawing) kept the fill and edge buffers of its 3D faces until it
/// drew again. It gives them back, and the next frame that draws it uploads
/// them again and draws what it drew before.
#[test]
#[ignore = "requires a GPU adapter"]
fn a_released_slot_keeps_no_3d_faces_and_draws_them_again() {
    use document::entities::{Face3D, ViewportRenderMode};
    use document::types::Vector3;

    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("GPU adapter");
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .expect("GPU device");
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut pipeline =
        MultiPipeline::new_headless(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);

    // A surface of 4 x 4 faces, 10 units a side, rising 5 units a column to
    // the east, in the middle half of the view.
    let mut scene = crate::scene::Scene::new();
    let height = |x: f64| x * 0.5;
    for column in 0..4 {
        for row in 0..4 {
            let (x, y) = (f64::from(column) * 10.0, f64::from(row) * 10.0);
            scene.add_entity(document::EntityType::Face3D(Face3D::new(
                Vector3::new(x, y, height(x)),
                Vector3::new(x + 10.0, y, height(x + 10.0)),
                Vector3::new(x + 10.0, y + 10.0, height(x + 10.0)),
                Vector3::new(x, y + 10.0, height(x)),
            )));
        }
    }
    scene.view_state.camera.borrow_mut().fit_to_bounds(
        glam::Vec3::new(-20.0, -20.0, 0.0),
        glam::Vec3::new(60.0, 60.0, 20.0),
        1.0,
    );
    let side = OFFSCREEN_SIDE as f32;
    let frame = || {
        scene.build_viewports(
            iced::Rectangle::with_size(iced::Size::new(side, side)),
            ViewportRenderMode::GouraudShadedWithEdges,
            None,
            false,
            false,
            [1.0; 4],
        )
    };
    let faces = |pipeline: &MultiPipeline, slot: usize| {
        let inner = &pipeline.inners[slot];
        (
            inner.gpu_face3d_fill.is_some(),
            !inner.gpu_face3d_edges.is_empty(),
        )
    };

    let shown = frame();
    let before = draw_offscreen(&device, &queue, &mut pipeline, &shown);
    let slot = pipeline.slot_by_instance[&shown.viewports[0].instance_id];
    assert_eq!(
        faces(&pipeline, slot),
        (true, true),
        "the frame uploads the faces' fill and edges"
    );
    let pixel = |pixels: &[u8], x: u32, y: u32| {
        let at = ((y * OFFSCREEN_SIDE + x) * 4) as usize;
        pixels[at..at + 4].to_vec()
    };
    let middle = OFFSCREEN_SIDE / 2;
    assert_ne!(
        pixel(&before, middle, middle),
        pixel(&before, 2, 2),
        "the faces show over the background"
    );

    pipeline.inners[slot].release_heavy_resources(&device);
    let released = &pipeline.inners[slot];
    assert!(
        released.gpu_face3d_fill.is_none(),
        "a released slot keeps no 3D face fill"
    );
    assert!(
        released.gpu_face3d_edges.is_empty(),
        "a released slot keeps no 3D face edges"
    );

    // Back on screen: the same drawing and view.
    let back = frame();
    let after = draw_offscreen(&device, &queue, &mut pipeline, &back);
    assert_eq!(
        pipeline.slot_by_instance[&back.viewports[0].instance_id],
        slot
    );
    assert_eq!(
        faces(&pipeline, slot),
        (true, true),
        "coming back uploads them again"
    );
    let differing = before
        .chunks_exact(4)
        .zip(after.chunks_exact(4))
        .filter(|(was, is)| was != is)
        .count();
    assert_eq!(differing, 0, "coming back draws what it drew before");

    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    assert!(
        block_on(validation.pop()).is_none(),
        "GPU validation failed"
    );
}

/// The same for a point cloud: a released slot gives back the instance
/// buffers of its points, and the next upload of the same set, by the frame
/// that draws the slot again, makes them resident again.
#[test]
#[ignore = "requires a GPU adapter"]
fn a_released_slot_keeps_no_point_cloud() {
    use crate::scene::model::point_cloud::{PlacedCloud, PointCloudSet, PointInstance};

    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("GPU adapter");
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .expect("GPU device");
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut pipeline = Pipeline::new(&device, &queue, wgpu::TextureFormat::Bgra8UnormSrgb);

    let instances = (0..1000u16)
        .map(|i| PointInstance {
            pos: [f32::from(i), 0.0, 0.0],
            pos_low: [0.0; 3],
            color: [255, 0, 0, 255],
            normal: [0; 4],
        })
        .collect();
    let set = PointCloudSet {
        point_size: 2.0,
        clouds: vec![std::sync::Arc::new(PlacedCloud { key: 7, instances })],
    };
    pipeline.upload_point_clouds(&device, &queue, &set);
    assert!(
        !pipeline.gpu_point_clouds.is_empty(),
        "the cloud is uploaded"
    );

    pipeline.release_heavy_resources(&device);
    assert!(
        pipeline.gpu_point_clouds.is_empty(),
        "a released slot keeps no point cloud"
    );

    pipeline.upload_point_clouds(&device, &queue, &set);
    assert!(
        !pipeline.gpu_point_clouds.is_empty(),
        "coming back uploads it again"
    );

    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    assert!(
        block_on(validation.pop()).is_none(),
        "GPU validation failed"
    );
}

/// The same for an image background and an environment map: a released slot
/// goes back to 1 x 1 textures, as a new slot starts, and the next frame that
/// draws it uploads the images again.
#[test]
#[ignore = "requires a GPU adapter"]
fn a_released_slot_keeps_no_background_image() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("GPU adapter");
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .expect("GPU device");
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut pipeline = Pipeline::new(&device, &queue, wgpu::TextureFormat::Bgra8UnormSrgb);

    let image = |width: u32, height: u32| crate::scene::model::image_model::DecodedImage {
        pixels: std::sync::Arc::new(vec![200; (width * height * 4) as usize]),
        width,
        height,
        source_width: width,
        source_height: height,
    };
    let (background, environment) = (image(512, 256), image(256, 128));
    let sizes = |pipeline: &Pipeline| {
        [&pipeline.background_texture, &pipeline.environment_texture]
            .map(|texture| (texture.width(), texture.height()))
    };
    pipeline.upload_background_images(&device, &queue, Some(&background), Some(&environment));
    assert_eq!(
        sizes(&pipeline),
        [(512, 256), (256, 128)],
        "the images are uploaded"
    );

    pipeline.release_heavy_resources(&device);
    assert_eq!(
        sizes(&pipeline),
        [(1, 1), (1, 1)],
        "a released slot keeps no background image"
    );

    pipeline.upload_background_images(&device, &queue, Some(&background), Some(&environment));
    assert_eq!(
        sizes(&pipeline),
        [(512, 256), (256, 128)],
        "coming back uploads them again"
    );

    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    assert!(
        block_on(validation.pop()).is_none(),
        "GPU validation failed"
    );
}

#[test]
#[ignore = "requires a GPU adapter"]
fn late_device_errors_invalidate_uploaded_content_and_targets() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter =
        block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).unwrap();
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .unwrap();
    let mut pipeline = <MultiPipeline as iced::widget::shader::Pipeline>::new(
        &device,
        &queue,
        wgpu::TextureFormat::Bgra8UnormSrgb,
    );
    let inner = &mut pipeline.inners[0];
    inner.cached_wire_id = 7;
    inner.wire_arena_id = 7;
    inner.ensure_depth_texture(&device, Size::new(512, 512));
    let before = gpu_errors_seen();
    let _rejected = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("rejected test allocation"),
        size: device.limits().max_buffer_size + 4,
        usage: wgpu::BufferUsages::VERTEX,
        mapped_at_creation: false,
    });
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    assert!(gpu_errors_seen() > before);
    inner.sync_gpu_error_epoch();
    assert_eq!(inner.cached_wire_id, u64::MAX);
    assert_eq!(inner.wire_arena_id, u64::MAX);
    assert_eq!(inner.alloc_size, Size::new(0, 0));
    assert_eq!(inner.background_source_id, usize::MAX);
    inner.cached_wire_id = 8;
    inner.sync_gpu_error_epoch();
    assert_eq!(
        inner.cached_wire_id, 8,
        "the same error must not invalidate twice"
    );
}

#[test]
#[ignore = "requires a GPU adapter"]
fn selected_circle_arc_ellipse_highlight_overlay() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("GPU adapter");
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .expect("GPU device");
    let mut pipeline = Pipeline::new(&device, &queue, wgpu::TextureFormat::Bgra8UnormSrgb);
    let depth = rustc_hash::FxHashMap::default();

    let mut circle_wire = WireModel::default();
    circle_wire.name = "circle_wire".into();
    circle_wire
        .tangent_geoms
        .push(crate::scene::model::wire_model::TangentGeom::PlanarCircle {
            center: [0.0, 0.0, 0.0],
            axis_x: [1.0, 0.0, 0.0],
            axis_y: [0.0, 1.0, 0.0],
            radius: 10.0,
        });

    let handle = document::Handle::new(100);
    let mut selected_handles = rustc_hash::FxHashSet::default();
    selected_handles.insert(handle);
    let hover_handles = rustc_hash::FxHashSet::default();

    let mut index = rustc_hash::FxHashMap::default();
    index.insert(handle.value(), vec![0]);
    pipeline.wire_handle_index = std::sync::Arc::new(index);

    let wires = vec![circle_wire];
    pipeline.upload_selected_wires(
        &device,
        &queue,
        &wires,
        &selected_handles,
        &hover_handles,
        &[],
        &depth,
        Some([0.0, 1.0, 1.0, 1.0]),
        None,
    );

    assert_eq!(pipeline.gpu_selected_circles.len(), 1);
    assert_eq!(pipeline.gpu_selected_circles[0].instance_count, 1);
    assert!(pipeline.gpu_selected_wires.is_empty());

    // Verify classic highlight mode (SELECTIONEFFECT 0 / selected_tint: None)
    pipeline.upload_selected_wires(
        &device,
        &queue,
        &wires,
        &selected_handles,
        &hover_handles,
        &[],
        &depth,
        None,
        None,
    );
    assert_eq!(pipeline.gpu_selected_circles.len(), 1);
    assert_eq!(pipeline.gpu_selected_circles[0].instance_count, 1);

    // Verify hover highlight
    let mut circle_hover = rustc_hash::FxHashSet::default();
    circle_hover.insert(handle);
    let empty_selected = rustc_hash::FxHashSet::default();
    pipeline.upload_selected_wires(
        &device,
        &queue,
        &wires,
        &empty_selected,
        &circle_hover,
        &[],
        &depth,
        None,
        None,
    );
    assert_eq!(pipeline.gpu_selected_circles.len(), 1);
    assert_eq!(pipeline.gpu_selected_circles[0].instance_count, 1);

    pipeline.ensure_depth_texture(&device, iced::Size::new(512, 512));
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("test_target"),
        size: wgpu::Extent3d {
            width: 512,
            height: 512,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Bgra8UnormSrgb,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let target = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("test_encoder"),
    });
    pipeline.render(
        &mut encoder,
        &target,
        iced::Rectangle::with_size(iced::Size::new(512.0, 512.0)),
        iced::Rectangle {
            x: 0,
            y: 0,
            width: 512,
            height: 512,
        },
        iced::Rectangle {
            x: 0,
            y: 0,
            width: 512,
            height: 512,
        },
        [0.0, 0.0, 0.0, 1.0],
        false,
        false,
        false,
    );
    queue.submit(Some(encoder.finish()));
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
}

#[test]
#[ignore = "requires a GPU adapter"]
fn thick_and_tapered_arc_gpu_rendering() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("GPU adapter");
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .expect("GPU device");
    let mut pipeline = Pipeline::new(&device, &queue, wgpu::TextureFormat::Bgra8UnormSrgb);

    // 1. Wide circular arc with pick triangles
    let mut wide_arc = WireModel::default();
    wide_arc.name = "wide_arc".into();
    wide_arc
        .tangent_geoms
        .push(crate::scene::model::wire_model::TangentGeom::Arc {
            center: [50.0, 50.0, 0.0],
            axis_x: [1.0, 0.0, 0.0],
            axis_y: [0.0, 1.0, 0.0],
            radius: 30.0,
            start_angle: 0.0,
            end_angle: std::f64::consts::PI,
        });
    wide_arc.world_width = 10.0;
    wide_arc.color = [1.0, 0.2, 0.2, 1.0];
    wide_arc.pick_tris = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    wide_arc.pick_tris_low = vec![[0.0; 3]; 3];

    // 2. Tapered circular arc
    let mut tapered_arc = WireModel::default();
    tapered_arc.name = "tapered_arc".into();
    tapered_arc
        .tangent_geoms
        .push(crate::scene::model::wire_model::TangentGeom::Arc {
            center: [150.0, 50.0, 0.0],
            axis_x: [1.0, 0.0, 0.0],
            axis_y: [0.0, 1.0, 0.0],
            radius: 40.0,
            start_angle: 0.2,
            end_angle: 2.8,
        });
    tapered_arc.world_width = 16.0;
    tapered_arc.taper_widths = vec![2.0, 16.0];
    tapered_arc.color = [0.2, 0.8, 1.0, 1.0];

    let wires = vec![wide_arc, tapered_arc];
    let depth_map = rustc_hash::FxHashMap::default();
    let circles = pipeline.upload_circles(&device, &queue, &wires, &depth_map);

    // Both curves must be routed to GPU analytical circle instances!
    assert!(!circles.is_empty(), "analytical circles must be uploaded");
    assert_eq!(circles[0].instance_count, 2);
    pipeline.gpu_circles = std::sync::Arc::new(circles);
    assert_eq!(pipeline.gpu_circles.len(), 1);
    assert_eq!(pipeline.gpu_circles[0].instance_count, 2);

    pipeline.ensure_depth_texture(&device, iced::Size::new(512, 512));
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("thick_arc_target"),
        size: wgpu::Extent3d {
            width: 512,
            height: 512,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Bgra8UnormSrgb,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let target = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("thick_arc_encoder"),
    });
    pipeline.render(
        &mut encoder,
        &target,
        iced::Rectangle::with_size(iced::Size::new(512.0, 512.0)),
        iced::Rectangle {
            x: 0,
            y: 0,
            width: 512,
            height: 512,
        },
        iced::Rectangle {
            x: 0,
            y: 0,
            width: 512,
            height: 512,
        },
        [0.0, 0.0, 0.0, 1.0],
        false,
        false,
        false,
    );
    queue.submit(Some(encoder.finish()));
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
}

#[test]
#[ignore = "requires a GPU adapter"]
fn tilted_3d_donut_and_thick_arc_gpu_rendering() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("GPU adapter");
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .expect("GPU device");
    let mut pipeline = Pipeline::new(&device, &queue, wgpu::TextureFormat::Bgra8UnormSrgb);

    // Setup 3D perspective camera with acute tilt
    let mut camera = crate::scene::view::camera::Camera::default();
    camera.projection = crate::scene::view::camera::Projection::Perspective;
    camera.distance = 200.0;
    camera.target = glam::DVec3::new(50.0, 50.0, 0.0);
    camera.rotation = glam::Quat::from_axis_angle(glam::Vec3::X, 1.1); // ~63 degree tilt (acute perspective)
    let bounds = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(512.0, 512.0));
    let uniforms = Uniforms::new(&camera, bounds, false);
    pipeline.upload_uniforms(&device, &queue, &uniforms);

    // Donut circular arc segments
    let mut donut = WireModel::default();
    donut.name = "donut".into();
    donut
        .tangent_geoms
        .push(crate::scene::model::wire_model::TangentGeom::Arc {
            center: [50.0, 50.0, 0.0],
            axis_x: [1.0, 0.0, 0.0],
            axis_y: [0.0, 1.0, 0.0],
            radius: 30.0,
            start_angle: 0.0,
            end_angle: std::f64::consts::PI,
        });
    donut
        .tangent_geoms
        .push(crate::scene::model::wire_model::TangentGeom::Arc {
            center: [50.0, 50.0, 0.0],
            axis_x: [1.0, 0.0, 0.0],
            axis_y: [0.0, 1.0, 0.0],
            radius: 30.0,
            start_angle: std::f64::consts::PI,
            end_angle: std::f64::consts::TAU,
        });
    donut.world_width = 12.0;
    donut.color = [0.2, 0.9, 0.3, 1.0];

    let wires = vec![donut];
    let depth_map = rustc_hash::FxHashMap::default();
    let circles = pipeline.upload_circles(&device, &queue, &wires, &depth_map);

    assert_eq!(circles.len(), 1);
    assert_eq!(circles[0].instance_count, 2);
    pipeline.gpu_circles = std::sync::Arc::new(circles);

    // Wide straight polyline segment on the 3D plane
    let mut straight_wide = WireModel::default();
    straight_wide.name = "wide_straight".into();
    straight_wide.points = vec![[0.0, 0.0, 0.0], [50.0, 50.0, 0.0]];
    straight_wide.world_width = 10.0;
    straight_wide.color = [0.9, 0.2, 0.3, 1.0];

    let wide_wires = vec![straight_wide];
    let gpu_wires = wire_gpu::WireGpu::from_run(
        &device,
        &queue,
        &wide_wires,
        &depth_map,
        false,
        pipeline.wire_const_bgl.as_ref(),
    );
    assert!(!gpu_wires.is_empty());
    pipeline.gpu_wires = std::sync::Arc::new(gpu_wires);

    pipeline.ensure_depth_texture(&device, iced::Size::new(512, 512));
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("tilted_donut_target"),
        size: wgpu::Extent3d {
            width: 512,
            height: 512,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Bgra8UnormSrgb,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let target = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("tilted_donut_encoder"),
    });
    pipeline.render(
        &mut encoder,
        &target,
        iced::Rectangle::with_size(iced::Size::new(512.0, 512.0)),
        iced::Rectangle {
            x: 0,
            y: 0,
            width: 512,
            height: 512,
        },
        iced::Rectangle {
            x: 0,
            y: 0,
            width: 512,
            height: 512,
        },
        [0.0, 0.0, 0.0, 1.0],
        false,
        false,
        false,
    );
    queue.submit(Some(encoder.finish()));
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
}

#[test]
#[ignore = "requires a GPU adapter"]
fn selected_ellipse_overlay() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("GPU adapter");
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .expect("GPU device");
    let mut pipeline = Pipeline::new(&device, &queue, wgpu::TextureFormat::Bgra8UnormSrgb);
    let depth = rustc_hash::FxHashMap::default();

    let mut ellipse_wire = WireModel::default();
    ellipse_wire.name = "ellipse_wire".into();
    ellipse_wire.tangent_geoms.push(
        crate::scene::model::wire_model::TangentGeom::PlanarEllipse {
            center: [0.0, 0.0, 0.0],
            major_axis: [10.0, 0.0, 0.0],
            normal: [0.0, 0.0, 1.0],
            minor_axis_ratio: 0.5,
            start_param: 0.0,
            end_param: std::f64::consts::TAU,
        },
    );

    let handle = document::Handle::new(200);
    let mut selected_handles = rustc_hash::FxHashSet::default();
    selected_handles.insert(handle);
    let hover_handles = rustc_hash::FxHashSet::default();

    let mut index = rustc_hash::FxHashMap::default();
    index.insert(handle.value(), vec![0]);
    pipeline.wire_handle_index = std::sync::Arc::new(index);

    let wires = vec![ellipse_wire];
    // Standard tint
    pipeline.upload_selected_wires(
        &device,
        &queue,
        &wires,
        &selected_handles,
        &hover_handles,
        &[],
        &depth,
        Some([0.0, 1.0, 1.0, 1.0]),
        None,
    );

    assert_eq!(pipeline.gpu_selected_ellipses.len(), 1);
    assert_eq!(pipeline.gpu_selected_ellipses[0].instance_count, 1);
    assert!(pipeline.gpu_selected_wires.is_empty());

    // Classic highlight mode (SELECTIONEFFECT 0 / selected_tint: None)
    pipeline.upload_selected_wires(
        &device,
        &queue,
        &wires,
        &selected_handles,
        &hover_handles,
        &[],
        &depth,
        None,
        None,
    );
    assert_eq!(pipeline.gpu_selected_ellipses.len(), 1);
    assert_eq!(pipeline.gpu_selected_ellipses[0].instance_count, 1);

    // Hover highlight
    let mut ellipse_hover = rustc_hash::FxHashSet::default();
    ellipse_hover.insert(handle);
    let empty_selected = rustc_hash::FxHashSet::default();
    pipeline.upload_selected_wires(
        &device,
        &queue,
        &wires,
        &empty_selected,
        &ellipse_hover,
        &[],
        &depth,
        None,
        None,
    );
    assert_eq!(pipeline.gpu_selected_ellipses.len(), 1);
    assert_eq!(pipeline.gpu_selected_ellipses[0].instance_count, 1);

    pipeline.ensure_depth_texture(&device, iced::Size::new(512, 512));
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("test_target_ellipse"),
        size: wgpu::Extent3d {
            width: 512,
            height: 512,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Bgra8UnormSrgb,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let target = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("test_encoder_ellipse"),
    });
    pipeline.render(
        &mut encoder,
        &target,
        iced::Rectangle::with_size(iced::Size::new(512.0, 512.0)),
        iced::Rectangle {
            x: 0,
            y: 0,
            width: 512,
            height: 512,
        },
        iced::Rectangle {
            x: 0,
            y: 0,
            width: 512,
            height: 512,
        },
        [0.0, 0.0, 0.0, 1.0],
        false,
        false,
        false,
    );
    queue.submit(Some(encoder.finish()));
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
}
#[test]
#[ignore = "requires a GPU adapter"]
fn highlight_chunks_reuse_unchanged_buckets_and_invalidate_on_geometry_change() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("GPU adapter");
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: adapter.limits(),
        ..Default::default()
    })).expect("GPU device");
    let mut pipeline = Pipeline::new(&device, &queue, wgpu::TextureFormat::Bgra8UnormSrgb);
    pipeline.prepare_highlight_wire_cache(7, 1);
    let wires: Vec<_> = (1..=1024).map(|n| {
        WireModel::solid(
            n.to_string(),
            vec![[n as f32, 0.0, 0.0], [n as f32, 1.0, 0.0]],
            [1.0, 1.0, 1.0, 1.0],
            false,
        )
    }).collect();
    let color = [0.1, 0.4, 1.0, 1.0];
    let key = color.map(f32::to_bits);
    let depth = rustc_hash::FxHashMap::default();
    let transient = rustc_hash::FxHashSet::default();
    let refs: Vec<_> = wires.iter().collect();
    let _ = pipeline.highlight_small_wire_chunks(&device, &queue, &refs, color, &depth, &transient);
    let unchanged = pipeline.highlight_wire_chunks[&(1, key)].gpu[0].instance_buffer.clone();
    let changed = pipeline.highlight_wire_chunks[&(0, key)].gpu[0].instance_buffer.clone();
    let refs: Vec<_> = wires.iter().skip(1).collect();
    let _ = pipeline.highlight_small_wire_chunks(&device, &queue, &refs, color, &depth, &transient);
    assert_eq!(pipeline.highlight_wire_chunks[&(1, key)].gpu[0].instance_buffer, unchanged);
    assert_ne!(pipeline.highlight_wire_chunks[&(0, key)].gpu[0].instance_buffer, changed);
    pipeline.prepare_highlight_wire_cache(8, 1);
    assert!(pipeline.highlight_wire_chunks.is_empty());
    assert_eq!(pipeline.highlight_wire_chunk_bytes, 0);
}

// Regression coverage for retaining committed highlights while a new box moves.
fn split_highlight_test_setup() -> (wgpu::Device, wgpu::Queue, Pipeline, Vec<WireModel>) {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("GPU adapter");
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .expect("GPU device");
    let mut pipeline = Pipeline::new(&device, &queue, wgpu::TextureFormat::Bgra8UnormSrgb);
    let wires: Vec<_> = (1..=3)
        .map(|n| {
            WireModel::solid(
                n.to_string(),
                vec![[n as f32, 0.0, 0.0], [n as f32, 1.0, 0.0]],
                [1.0; 4],
                false,
            )
        })
        .collect();
    pipeline.wire_handle_index = std::sync::Arc::new(
        [(1, vec![0]), (2, vec![1]), (3, vec![2])]
            .into_iter()
            .collect(),
    );
    pipeline.prepare_highlight_wire_cache(1, 1);
    (device, queue, pipeline, wires)
}

fn handles(values: &[u64]) -> rustc_hash::FxHashSet<Handle> {
    values.iter().copied().map(Handle::new).collect()
}

const SPLIT_TINT: Option<[f32; 4]> = Some([0.1, 0.4, 1.0, 1.0]);

#[test]
#[ignore = "requires a GPU adapter"]
fn split_highlight_reuses_selection_when_hover_changes() {
    let (device, queue, mut p, wires) = split_highlight_test_setup();
    let selected = handles(&[1]);
    let annotation = std::sync::Arc::new(Vec::new());
    let depth = rustc_hash::FxHashMap::default();
    let upload = |p: &mut Pipeline, hovered: u64| {
        p.upload_split_highlights(
            &device,
            &queue,
            &wires,
            &selected,
            &handles(&[hovered]),
            &annotation,
            &[],
            &depth,
            SPLIT_TINT,
            1,
            1,
            false,
            true,
            (hovered, 0),
            None,
        )
    };
    upload(&mut p, 2);
    let cache = p.selected_highlight_gpu_cache.as_ref().unwrap();
    let old = cache.wires[0].instance_buffer.clone();
    upload(&mut p, 3);
    let cache = p.selected_highlight_gpu_cache.as_ref().unwrap();
    assert_eq!(old, cache.wires[0].instance_buffer);
    assert_eq!(p.gpu_selected_wires.len(), 2);
}

#[test]
#[ignore = "requires a GPU adapter"]
fn split_highlight_rebuilds_when_selection_changes() {
    let (device, queue, mut p, wires) = split_highlight_test_setup();
    let annotation = std::sync::Arc::new(Vec::new());
    let depth = rustc_hash::FxHashMap::default();
    let empty = rustc_hash::FxHashSet::default();
    for selected in [1, 2] {
        p.upload_split_highlights(
            &device,
            &queue,
            &wires,
            &handles(&[selected]),
            &empty,
            &annotation,
            &[],
            &depth,
            SPLIT_TINT,
            1,
            1,
            true,
            true,
            (0, 0),
            None,
        );
    }
    let cache = p.selected_highlight_gpu_cache.as_ref().unwrap();
    assert_eq!(cache.selected, handles(&[2]));
}

#[test]
#[ignore = "requires a GPU adapter"]
fn split_highlight_rebuilds_when_depth_changes() {
    let (device, queue, mut p, wires) = split_highlight_test_setup();
    let annotation = std::sync::Arc::new(Vec::new());
    let depth = rustc_hash::FxHashMap::default();
    let selected = handles(&[1]);
    let empty = rustc_hash::FxHashSet::default();
    for generation in [1, 2] {
        p.upload_split_highlights(
            &device,
            &queue,
            &wires,
            &selected,
            &empty,
            &annotation,
            &[],
            &depth,
            SPLIT_TINT,
            1,
            generation,
            true,
            false,
            (0, 0),
            None,
        );
    }
    let cache = p.selected_highlight_gpu_cache.as_ref().unwrap();
    assert_eq!(cache.depth_generation, 2);
}

/// A dimension draws its arrowheads from its own `*D` block, so a drawing
/// with thousands of dimensions holds thousands of instanced block fills.
/// The fill upload, which runs again after an edit such as COPY, packs them
/// into shared buffers instead of creating a vertex and an instance buffer
/// for each block: thousands of buffers took more than a second (#3231).
/// Each block still draws its own triangles at its own place.
#[test]
#[ignore = "requires a GPU adapter"]
fn block_fills_share_their_gpu_buffers() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("GPU adapter");
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .expect("GPU device");
    const BLOCKS: u64 = 1000;
    let fill = |source_id: u64, copy: u64| {
        let x = source_id as f32;
        let mut wire = WireModel {
            name: (source_id * 10 + copy).to_string().into(),
            render_instance: Some(crate::scene::model::instance_model::RenderInstance {
                source_id,
                translation: [0.0, copy as f64 * 5.0, 0.0],
            }),
            ..Default::default()
        };
        // One arrowhead triangle, a different shape in each block.
        wire.fill_tris = vec![
            [x, 0.0, 0.0],
            [x + 1.0, 0.5, 0.0],
            [x, 1.0 + x * 0.001, 0.0],
        ];
        wire
    };
    // Each block placed twice, so every chunk draws more than one instance.
    let wires: Vec<WireModel> = (1..=BLOCKS)
        .flat_map(|source| [fill(source, 0), fill(source, 1)])
        .collect();
    let gpu = face3d_gpu::Face3DGpu::from_wires(
        &device,
        &queue,
        &[],
        &wires,
        true,
        true,
        glam::Vec3::Z,
        &rustc_hash::FxHashMap::default(),
    );
    assert!(gpu.block_chunks_3d.is_empty());
    let chunks = &gpu.block_chunks_2d;
    // Buffers are told apart by handle; a set of them trips clippy.
    let mut buffers: Vec<&wgpu::Buffer> = Vec::new();
    for buffer in chunks
        .iter()
        .flat_map(|chunk| [&chunk.vertex_buffer, &chunk.instance_buffer])
    {
        if !buffers.contains(&buffer) {
            buffers.push(buffer);
        }
    }
    assert!(
        buffers.len() <= 4,
        "{} block fills uploaded {} buffers",
        BLOCKS,
        buffers.len()
    );
    // Every block keeps its own three vertices, drawn at both its places.
    assert_eq!(chunks.len() as u64, BLOCKS);
    assert!(chunks
        .iter()
        .all(|chunk| chunk.vertex_count == 3 && chunk.instance_count == 2));
    // No two blocks draw the same vertices or the same places.
    let instance_size = std::mem::size_of::<face3d_gpu::Face3DInstance>() as u64;
    let index = |buffer: &wgpu::Buffer| buffers.iter().position(|b| *b == buffer).unwrap();
    let mut vertices = std::collections::HashSet::new();
    let mut places = std::collections::HashSet::new();
    for chunk in chunks {
        for vertex in chunk.vertices() {
            assert!(vertices.insert((index(&chunk.vertex_buffer), vertex)));
        }
        assert_eq!(chunk.instance_offset % instance_size, 0);
        for place in 0..u64::from(chunk.instance_count) {
            let byte = chunk.instance_offset + place * instance_size;
            assert!(places.insert((index(&chunk.instance_buffer), byte)));
            assert!(byte + instance_size <= chunk.instance_buffer.size());
        }
        let vertex_size = std::mem::size_of::<face3d_gpu::Face3DVertex>() as u64;
        assert!(u64::from(chunk.vertices().end) * vertex_size <= chunk.vertex_buffer.size());
    }
}
