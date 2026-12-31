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
        render_instance: Some(Box::new(crate::scene::model::instance_model::RenderInstance {
            source_id: 1,
            translation: [x, 0.0, 0.0],
        })),
        geom: std::sync::Arc::new(crate::scene::WireGeom {
            points: vec![[x as f32, 0.0, 0.0], [x as f32 + 1.0, 0.0, 0.0]].into(),
            ..crate::scene::WireGeom::default()
        }),
        ..Default::default()
    };
    let first = block(1, 10.0);
    let second = block(2, 20.0);
    let depth = crate::scene::slot_table::DrawDepthMap::from_iter([(1, [0.1, 0.01]), (2, [0.2, 0.01])]);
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
                    points: vec![[x, 0.0, 0.0], [x + 1.0, 0.0, 0.0]].into(),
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

#[test]
#[ignore = "requires a GPU adapter"]
fn large_layer_run_keeps_gpu_bytes_and_neighbours_on_hide_restore_and_edit() {
    let (device, queue) = test_device();
    let pipeline = Pipeline::new(&device, &queue, wgpu::TextureFormat::Bgra8UnormSrgb);
    let Some(layout) = pipeline.wire_const_bgl.as_ref() else {
        return;
    };
    let depth = crate::scene::slot_table::DrawDepthMap::from_iter([(2, [0.25, 0.125])]);
    // A long reference between two other handles. Each wire has distinct
    // positions, a depth override and some transparency, so order matters.
    let count = 5001;
    let line = |index: usize, z: f32| {
        let name = if index == 0 {
            "1"
        } else if index == count + 1 {
            "3"
        } else {
            "2"
        };
        let mut wire = WireModel::solid(
            name.to_string(),
            vec![[0.0, index as f32, z], [1.0, index as f32, z]],
            [0.2, 0.5, 0.8, 0.5],
            false,
        );
        wire.set_depth_override(Some(index as f32 / 10000.0));
        wire
    };
    let mut wires: Vec<_> = (0..count + 2).map(|i| line(i, 0.0)).collect();
    let mut arena = wire_arena::WireArena::build(
        &device,
        &queue,
        &wires.iter().collect::<Vec<_>>(),
        &depth,
        layout,
        false,
    )
    .unwrap();
    let compare = |buffer: &wgpu::Buffer, offset: u64, bytes: &[u8]| {
        let size = bytes.len() as u64;
        let out = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("wire arena readback"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(buffer, offset, &out, 0, size);
        queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        out.slice(..)
            .map_async(wgpu::MapMode::Read, move |r| tx.send(r).unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        rx.recv().unwrap().unwrap();
        let mapped = out.slice(..).get_mapped_range();
        assert_eq!(mapped.iter().zip(bytes).position(|(a, b)| a != b), None);
    };
    let check = |arena: &wire_arena::WireArena, wires: &[WireModel], hidden: bool| {
        let mut instances = Vec::new();
        let mut consts = Vec::new();
        for (i, w) in wires.iter().enumerate() {
            let (items, mut c) = wire_gpu::emit_wire_native(
                w,
                1 + i as u32,
                w.color,
                wire_gpu::wire_draw_depth(w, &depth),
            );
            if hidden && (1..=count).contains(&i) {
                c.hidden = 1.0;
            }
            instances.extend(items);
            consts.push(c);
        }
        let gpu = &arena.wire_gpus()[0];
        assert_eq!(gpu.instance_count as usize, instances.len());
        compare(&gpu.instance_buffer, 0, bytemuck::cast_slice(&instances));
        // Constant slot zero is reserved for deleted segments.
        compare(
            gpu.const_buffer.as_ref().unwrap(),
            std::mem::size_of::<wire_gpu::WireConst>() as u64,
            bytemuck::cast_slice(&consts),
        );
    };
    check(&arena, &wires, false);
    // A visibility-only rebuild on a regional view has no edit patch.
    // Reuse both buffers and verify their actual contents before patching.
    let before = arena.wire_gpus();
    arena = wire_arena::WireArena::build_reusing(
        &device,
        &queue,
        &wires.iter().collect::<Vec<_>>(),
        &depth,
        layout,
        false,
        Some(arena),
    )
    .unwrap();
    let after = arena.wire_gpus();
    assert_eq!(before[0].instance_buffer, after[0].instance_buffer);
    assert_eq!(before[0].const_buffer, after[0].const_buffer);
    check(&arena, &wires, false);
    let handle = Handle::new(2);
    for (hidden, edited) in [(true, false), (false, false), (false, true)] {
        if edited {
            wires[count] = line(count, 7.0);
        }
        let mut runs = rustc_hash::FxHashMap::default();
        if !hidden {
            runs.insert(handle, wires[1..=count].iter().collect());
        }
        assert!(arena.patch(
            &queue,
            &[(handle, crate::scene::ChangeKind::Modified)],
            &runs,
            false,
            true,
            &depth,
            &mut None,
        ));
        check(&arena, &wires, hidden);
    }

    // Same number of segments, handles and constants, different last chunk.
    wires[count] = line(count, 9.0);
    arena = wire_arena::WireArena::build_reusing(
        &device,
        &queue,
        &wires.iter().collect::<Vec<_>>(),
        &depth,
        layout,
        false,
        Some(arena),
    )
    .unwrap();
    assert_ne!(
        before[0].instance_buffer,
        arena.wire_gpus()[0].instance_buffer
    );
    check(&arena, &wires, false);
}

#[test]
#[ignore = "requires a GPU adapter"]
fn visibility_rebuild_reuses_only_matching_order_geometry_and_style() {
    let (device, queue) = test_device();
    let pipeline = Pipeline::new(&device, &queue, wgpu::TextureFormat::Bgra8UnormSrgb);
    let Some(layout) = pipeline.wire_const_bgl.as_ref() else {
        return;
    };
    let depth = crate::scene::slot_table::DrawDepthMap::from_iter([(1, [0.25, 0.125])]);
    let line = |handle: u64, x: f32| {
        WireModel::solid(
            handle.to_string(),
            vec![[x, 0.0, 0.0], [x, 1.0, 0.0]],
            [1.0; 4],
            false,
        )
    };
    let mut wires = [line(1, 0.0), line(2, 2.0)];
    let build = |wires: &[WireModel], previous| {
        wire_arena::PersistentWireArena::build_reusing(
            &device,
            &queue,
            &wires.iter().collect::<Vec<_>>(),
            &depth,
            Some(layout),
            false,
            previous,
        )
        .unwrap()
    };
    let mut arena = build(&wires, None);
    let rebuild = |old: wire_arena::PersistentWireArena, wires: &[WireModel], reuse: bool| {
        let before = old.wire_gpus();
        let new = build(wires, Some(old));
        let after = new.wire_gpus();
        assert_eq!(before[0].instance_buffer == after[0].instance_buffer, reuse);
        assert_eq!(before[0].const_buffer == after[0].const_buffer, reuse);
        new
    };
    arena = rebuild(arena, &wires, true);
    wires.swap(0, 1);
    arena = rebuild(arena, &wires, false);
    wires[0].color = [0.0, 0.5, 1.0, 0.4];
    arena = rebuild(arena, &wires, false);
    wires[1] = line(1, 3.0);
    arena = rebuild(arena, &wires, false);
    arena = rebuild(arena, &wires, true);
    assert!(arena.patch(
        &queue,
        &[(Handle::new(1), crate::scene::ChangeKind::Modified)],
        &rustc_hash::FxHashMap::default(),
        false,
        true,
        &depth,
        &mut None,
    ));
    // The hidden slot must not be reused as if it were still visible.
    arena = rebuild(arena, &wires, false);
    let _ = rebuild(arena, &wires, true);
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
    let depth = crate::scene::slot_table::DrawDepthMap::default();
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
            points: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]].into(),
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
        (gpu_budget::max_elements_grouped::<text_gpu::TextVertex>(&device, 4) / 4 + 1) * 4
    ];
    let text = text_gpu::upload_vertices(&device, &queue, &vertices);
    assert_eq!(text.len(), 2);
    assert_eq!(
        text.iter()
            .map(|chunk| chunk.quads as usize)
            .sum::<usize>(),
        vertices.len() / 4
    );
    assert!(text
        .iter()
        .all(|chunk| chunk.vertex_buffer.size() <= budget
            && chunk.triangles.index_buffer.size() <= budget));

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
    let (mesh, total) = mesh_gpu::build_mesh_batch(&device, &queue, &[first, second], &Default::default());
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
    let (mut mesh, total) = mesh_gpu::build_mesh_batch(&device, &queue, &repeated, &Default::default());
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

    let (chunks, total) = mesh_gpu::build_mesh_batch(&device, &queue, &placements, &Default::default());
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

#[test]
#[ignore = "requires a GPU adapter"]
fn a_returning_layout_takes_the_full_size_targets_of_the_view_it_left() {
    use std::sync::atomic::Ordering::Relaxed;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter =
        block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).unwrap();
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .unwrap();
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut pipeline = <MultiPipeline as iced::widget::shader::Pipeline>::new(
        &device,
        &queue,
        wgpu::TextureFormat::Bgra8UnormSrgb,
    );
    let scene = std::sync::Arc::new(());
    let other_scene = std::sync::Arc::new(());
    let window = Size::new(1000, 700);
    // Frame 1: the model view of this scene, and a view of another scene,
    // both at the window's size.
    let slots = pipeline.resolve_slots(&device, &queue, &[10, 30]);
    let (model, foreign) = (slots[0], slots[1]);
    for (slot, id, owner) in [(model, 10, &scene), (foreign, 30, &other_scene)] {
        pipeline.inners[slot].slot_id = id;
        pipeline.inners[slot].slot_owner = std::sync::Arc::downgrade(owner);
        pipeline.inners[slot].ensure_depth_texture(&device, window);
    }
    let full = pipeline.inners[model].alloc_size;

    // A view drawn this frame keeps its targets.
    let sheet = pipeline.resolve_slots(&device, &queue, &[20])[0];
    pipeline.inners[sheet].slot_id = 20;
    pipeline.inners[sheet].slot_owner = std::sync::Arc::downgrade(&scene);
    pipeline.adopt_idle_targets(&device, sheet, window, &std::sync::Arc::downgrade(&scene));
    assert_eq!(pipeline.inners[model].alloc_size, full, "the model view drew this frame");

    // Frame 2: back on the sheet. It takes the model view's targets, not
    // those of the other scene's view.
    pipeline.frame_rendered.store(true, Relaxed);
    let sheet = pipeline.resolve_slots(&device, &queue, &[20])[0];
    pipeline.adopt_idle_targets(&device, sheet, window, &std::sync::Arc::downgrade(&scene));
    assert_eq!(pipeline.inners[sheet].alloc_size, full);
    assert_eq!(pipeline.inners[model].alloc_size, Size::new(0, 0));
    assert!(pipeline.inners[model].targets_released);
    assert_eq!(pipeline.inners[sheet].render_sig, u64::MAX, "the sheet draws, not blits");
    assert_eq!(pipeline.inners[foreign].alloc_size, full, "another scene's view is not taken");
    // What the sheet now holds is what it would have allocated.
    pipeline.inners[sheet].ensure_depth_texture(&device, window);
    assert_eq!(pipeline.inners[sheet].alloc_size, full);

    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    assert!(block_on(validation.pop()).is_none(), "GPU validation failed");
}

/// The side, in pixels, of the frames `draw_offscreen` draws.
pub(super) const OFFSCREEN_SIDE: u32 = 256;

/// Prepare and draw `frame` off screen, as the headless capture does, and
/// read its pixels back (RGBA, `OFFSCREEN_SIDE` pixels square).
pub(super) fn draw_offscreen(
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
            scene.add_entity(document::EntityType::Face3D(Box::new(Face3D::new(
                Vector3::new(x, y, height(x)),
                Vector3::new(x + 10.0, y, height(x + 10.0)),
                Vector3::new(x + 10.0, y + 10.0, height(x + 10.0)),
                Vector3::new(x, y + 10.0, height(x)),
            ))));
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
        clouds: vec![std::sync::Arc::new(PlacedCloud { key: 7, instances, ..Default::default() })],
        entities: Vec::new(),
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
    let depth = crate::scene::slot_table::DrawDepthMap::default();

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
    // SELECTIONEFFECT toggles glow in the composite, not the tint in the mask.
    for glow in [true, false] {
        pipeline.upload_halo(&queue, 1.0, 0.0, 0.0, glow, None);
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
    }

    // Removing the tint clears the selection mask. Hover remains independent.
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
    assert!(pipeline.gpu_selected_circles.is_empty());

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
    let depth_map = crate::scene::slot_table::DrawDepthMap::default();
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
    let depth_map = crate::scene::slot_table::DrawDepthMap::default();
    let circles = pipeline.upload_circles(&device, &queue, &wires, &depth_map);

    assert_eq!(circles.len(), 1);
    assert_eq!(circles[0].instance_count, 2);
    pipeline.gpu_circles = std::sync::Arc::new(circles);

    // Wide straight polyline segment on the 3D plane
    let mut straight_wide = WireModel::default();
    straight_wide.name = "wide_straight".into();
    straight_wide.points = vec![[0.0, 0.0, 0.0], [50.0, 50.0, 0.0]].into();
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
    let depth = crate::scene::slot_table::DrawDepthMap::default();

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
    // SELECTIONEFFECT toggles glow in the composite, not the tint in the mask.
    for glow in [true, false] {
        pipeline.upload_halo(&queue, 1.0, 0.0, 0.0, glow, None);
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
    }

    // Removing the tint clears the selection mask. Hover remains independent.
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
    assert!(pipeline.gpu_selected_ellipses.is_empty());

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
    let depth = crate::scene::slot_table::DrawDepthMap::default();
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
    let depth = crate::scene::slot_table::DrawDepthMap::default();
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
    let depth = crate::scene::slot_table::DrawDepthMap::default();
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
    let depth = crate::scene::slot_table::DrawDepthMap::default();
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
            render_instance: Some(Box::new(crate::scene::model::instance_model::RenderInstance {
                source_id,
                translation: [0.0, copy as f64 * 5.0, 0.0],
            })),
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
        &crate::scene::slot_table::DrawDepthMap::default(),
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

/// Instance ids of two viewports of one sheet: a zoom leaves the second off
/// the canvas and keeps the first on it.
const SHEET_ON_CANVAS: u64 = 10;
const SHEET_OFF_CANVAS: u64 = 20;
/// The scene's geometry epoch every frame of these tests is built at.
const SHEET_EPOCH: u64 = 1;

/// A device, requested as the other GPU tests here request one.
pub(super) fn test_device() -> (wgpu::Device, wgpu::Queue) {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("GPU adapter");
    block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .expect("GPU device")
}

/// The slots of the view's shader widget, built as that widget builds them.
fn test_multi_pipeline(device: &wgpu::Device, queue: &wgpu::Queue) -> MultiPipeline {
    <MultiPipeline as iced::widget::shader::Pipeline>::new(
        device,
        queue,
        wgpu::TextureFormat::Bgra8UnormSrgb,
    )
}

/// Give viewports their slots as the view's prepare does: `resolve_slots`,
/// then each slot takes its viewport's id and is drawn at `SHEET_EPOCH`.
fn claim_slots(
    pipeline: &mut MultiPipeline,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    ids: &[u64],
) -> Vec<usize> {
    let slots = pipeline.resolve_slots(device, queue, ids);
    for (&slot, &id) in slots.iter().zip(ids) {
        pipeline.inners[slot].slot_id = id;
    }
    pipeline.note_off_canvas(&slots, &[], SHEET_EPOCH);
    slots
}

/// One frame as the slot release sees it: the frame before was rendered,
/// `drawn` are this frame's viewports, and `off_canvas` the viewports of the
/// shown layout it leaves off the canvas, noted right after `resolve_slots`
/// as the view's prepare notes them. Returns how many slots were released in
/// full.
fn idle_frame(
    pipeline: &mut MultiPipeline,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    drawn: &[u64],
    off_canvas: &[u64],
    urgent: bool,
) -> usize {
    pipeline
        .frame_rendered
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let slots = pipeline.resolve_slots(device, queue, drawn);
    pipeline.note_off_canvas(&slots, off_canvas, SHEET_EPOCH);
    pipeline.release_idle_slots(device, &slots, urgent)
}

/// Two viewports of one sheet, each slot with 512x512 render targets. The one
/// a zoom leaves off the canvas draws ranges of another slot's arena, as a
/// sheet viewport does. It also holds a shadow map, a text upload and block
/// uploads of its own, as a viewport that freezes a layer does. The test keeps
/// a handle on each upload to tell it from a new one.
struct SheetViewports {
    device: wgpu::Device,
    queue: wgpu::Queue,
    validation: wgpu::ErrorScopeGuard,
    pipeline: MultiPipeline,
    on_canvas: usize,
    off_canvas: usize,
    /// Draw ranges over the lending slot's arena buffers.
    lent: std::sync::Arc<Vec<WireGpu>>,
    /// The lending slot's chunked fallback, shared with it.
    fallback: std::sync::Arc<Vec<WireGpu>>,
    /// Block uploads of its own.
    kept: std::sync::Arc<Vec<BlockWireGpu>>,
    text: std::sync::Arc<text_set::TextSet>,
}

impl SheetViewports {
    fn new() -> Self {
        let (device, queue) = test_device();
        let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let mut pipeline = test_multi_pipeline(&device, &queue);
        let slots = claim_slots(
            &mut pipeline,
            &device,
            &queue,
            &[SHEET_ON_CANVAS, SHEET_OFF_CANVAS],
        );
        for &slot in &slots {
            pipeline.inners[slot].ensure_depth_texture(&device, Size::new(512, 512));
        }
        let (on_canvas, off_canvas) = (slots[0], slots[1]);

        let depth: crate::scene::slot_table::DrawDepthMap = crate::scene::slot_table::DrawDepthMap::default();
        let line = WireModel::solid(
            "1".to_string(),
            vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
            [1.0; 4],
            false,
        );
        let const_bgl = pipeline.inners[off_canvas].wire_const_bgl.clone();
        let ranges = || {
            std::sync::Arc::new(WireGpu::from_run(
                &device,
                &queue,
                std::slice::from_ref(&line),
                &depth,
                false,
                const_bgl.as_ref(),
            ))
        };
        let (lent, fallback) = (ranges(), ranges());
        let block = WireModel {
            name: "2".to_string().into(),
            render_instance: Some(Box::new(crate::scene::model::instance_model::RenderInstance {
                source_id: 1,
                translation: [10.0, 0.0, 0.0],
            })),
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points: vec![[10.0, 0.0, 0.0], [11.0, 0.0, 0.0]].into(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let mut block_geometry = wire_gpu::BlockGeometryCache::default();
        let kept = std::sync::Arc::new(pipeline.inners[off_canvas].upload_block_wires(
            &device,
            &queue,
            &[(&block).into()],
            &depth,
            &mut block_geometry,
        ));
        let text: std::sync::Arc<text_set::TextSet> = std::sync::Arc::default();
        assert!(
            !lent.is_empty() && !kept.is_empty(),
            "real uploads to keep or give back"
        );

        let camera = crate::scene::view::camera::Camera::default();
        let bounds = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(64.0, 64.0));
        let mut shadows = Uniforms::new(&camera, bounds, false);
        shadows.shadow_params[0] = 1.0;
        let projection =
            glam::camera::rh::proj::directx::orthographic(-50.0, 50.0, -50.0, 50.0, 0.1, 1000.0);
        let eye = glam::DVec3::new(0.0, 0.0, 100.0);
        let slot = &mut pipeline.inners[off_canvas];
        slot.upload_uniforms(&device, &queue, &shadows);
        // A device error anywhere in this process skips the allocation: run
        // the test alone if this fails.
        assert!(slot.shadow_full.is_some(), "a shadow map to give back");
        slot.wire_borrowed = true;
        slot.cached_arena_id = 5;
        slot.gpu_wires = std::sync::Arc::clone(&lent);
        slot.wire_arena_fallback = std::sync::Arc::clone(&fallback);
        slot.wire_arena_fallback_kind = Some(false);
        // A selection tinted through the lending slot's arena.
        slot.gpu_selected_wires = lent.iter().cloned().collect();
        slot.cached_selection = (5, 1);
        slot.cached_hover_generation = Some(1);
        slot.wire_cull_key = (1, 2, 3, 4);
        slot.wire_cull_view = Some(wire_arena::WireCullView::new(projection, eye, 512, 512));
        slot.gpu_block_wires = std::sync::Arc::clone(&kept);
        slot.analytic_key = 7;
        slot.analytic_own = true;
        slot.cached_text_source = Some(std::sync::Arc::clone(&text));
        slot.render_sig = 99;
        Self {
            device,
            queue,
            validation,
            pipeline,
            on_canvas,
            off_canvas,
            lent,
            fallback,
            kept,
            text,
        }
    }

    /// One frame that draws the first viewport and names `listed` off the
    /// canvas.
    fn frame(&mut self, listed: &[u64], urgent: bool) -> usize {
        idle_frame(
            &mut self.pipeline,
            &self.device,
            &self.queue,
            &[SHEET_ON_CANVAS],
            listed,
            urgent,
        )
    }

    fn on_canvas_slot(&self) -> &Pipeline {
        &self.pipeline.inners[self.on_canvas]
    }

    fn off_canvas_slot(&self) -> &Pipeline {
        &self.pipeline.inners[self.off_canvas]
    }

    /// Wait for the device, then fail on any validation error since `new`.
    fn assert_no_validation_errors(self) {
        let Self {
            device,
            queue,
            validation,
            ..
        } = self;
        queue.submit([]);
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        assert!(
            block_on(validation.pop()).is_none(),
            "GPU validation failed"
        );
    }
}

/// A viewport that a zoom or a pan leaves off the shown sheet comes back with
/// the next zoom or pan, and rebuilding what it draws cost 0.56-0.77 s. Idle
/// for `TARGETS_IDLE_FRAMES`, its slot gives back only what drawing needs and
/// keeps its uploads with the keys that describe them. Once no frame lists it
/// for `SLOT_IDLE_FRAMES`, it goes as any cold slot does.
#[test]
#[ignore = "requires a GPU adapter"]
fn an_off_canvas_slot_gives_back_only_its_targets_until_its_layout_is_left() {
    let mut sheet = SheetViewports::new();
    for frame in 1..=SLOT_IDLE_FRAMES + 6 {
        assert_eq!(
            sheet.frame(&[SHEET_OFF_CANVAS], false),
            0,
            "frame {frame}: no viewport of the shown sheet is released"
        );
        assert_eq!(
            sheet.off_canvas_slot().targets_released,
            frame >= TARGETS_IDLE_FRAMES,
            "frame {frame}: its targets go after TARGETS_IDLE_FRAMES idle frames"
        );
    }
    let slot = sheet.off_canvas_slot();
    assert_eq!(
        slot.alloc_size,
        Size::new(0, 0),
        "render targets given back"
    );
    assert!(slot.shadow_full.is_none(), "shadow map given back");
    assert_eq!(
        slot.render_sig,
        u64::MAX,
        "the return draws, not blits an empty target"
    );
    assert!(!std::sync::Arc::ptr_eq(&slot.gpu_wires, &sheet.lent));
    assert_eq!(
        std::sync::Arc::strong_count(&sheet.lent),
        1,
        "borrowed ranges given back: they kept the lender's buffers alive"
    );
    assert_eq!(
        std::sync::Arc::strong_count(&sheet.fallback),
        1,
        "the borrowed fallback too"
    );
    assert_eq!(
        slot.wire_cull_key,
        (u64::MAX, u64::MAX, 0, 0),
        "the return culls again"
    );
    assert!(slot.wire_cull_view.is_none());
    assert_eq!(
        slot.wire_arena_fallback_kind, None,
        "no fallback without its ranges"
    );
    assert!(
        slot.gpu_selected_wires.is_empty(),
        "the selection tinted through the lender's arena is given back"
    );
    assert_eq!(
        (slot.cached_selection, slot.cached_hover_generation),
        ((u64::MAX, u64::MAX), None),
        "and tinted again on the return"
    );
    assert!(
        std::sync::Arc::ptr_eq(&slot.gpu_block_wires, &sheet.kept),
        "its own block uploads stay"
    );
    assert_eq!(
        (slot.analytic_key, slot.analytic_own),
        (7, true),
        "with the key that describes them"
    );
    assert!(
        slot.cached_text_source
            .as_ref()
            .is_some_and(|text| std::sync::Arc::ptr_eq(text, &sheet.text)),
        "its text upload stays"
    );
    assert!(
        slot.wire_borrowed && slot.cached_arena_id == 5,
        "the borrow keys stay"
    );
    assert_eq!(slot.slot_id, SHEET_OFF_CANVAS);
    assert_eq!(
        sheet.pipeline.slot_by_instance.get(&SHEET_OFF_CANVAS),
        Some(&sheet.off_canvas),
        "the viewport keeps its slot"
    );
    assert_eq!(sheet.on_canvas_slot().alloc_size, Size::new(512, 512));

    // From here no frame lists it, as when its layout is no longer shown.
    let released: Vec<usize> = (1..=SLOT_IDLE_FRAMES + 6)
        .map(|_| sheet.frame(&[], false))
        .collect();
    let expected: Vec<usize> = (1..=SLOT_IDLE_FRAMES + 6)
        .map(|frame| usize::from(frame == SLOT_IDLE_FRAMES))
        .collect();
    assert_eq!(
        released, expected,
        "released once, SLOT_IDLE_FRAMES frames after a frame last listed it"
    );
    let slot = sheet.off_canvas_slot();
    assert!(!std::sync::Arc::ptr_eq(&slot.gpu_block_wires, &sheet.kept));
    assert_eq!(
        std::sync::Arc::strong_count(&sheet.kept),
        1,
        "its uploads are gone"
    );
    assert_eq!((slot.analytic_key, slot.analytic_own), (u64::MAX, false));
    assert!(slot.cached_text_source.is_none());
    assert_eq!(slot.cached_arena_id, u64::MAX);
    assert!(!slot.targets_released, "a released slot holds nothing");
    assert_eq!(sheet.on_canvas_slot().alloc_size, Size::new(512, 512));
    sheet.assert_no_validation_errors();
}

/// Memory pressure takes everything from an off-canvas slot, as it does from
/// any slot nobody draws (#1017): even from a parked one, which holds no
/// arena and no target but still holds uploads.
#[test]
#[ignore = "requires a GPU adapter"]
fn memory_pressure_still_takes_everything_from_off_canvas_slots() {
    let mut sheet = SheetViewports::new();
    for _ in 0..SLOT_IDLE_FRAMES {
        sheet.frame(&[SHEET_OFF_CANVAS], false);
    }
    let slot = sheet.off_canvas_slot();
    assert!(
        slot.targets_released && slot.alloc_size == Size::new(0, 0),
        "parked"
    );
    assert!(std::sync::Arc::ptr_eq(&slot.gpu_block_wires, &sheet.kept));

    assert_eq!(
        sheet.frame(&[SHEET_OFF_CANVAS], true),
        1,
        "under memory pressure the frame's off-canvas list keeps nothing"
    );
    let slot = sheet.off_canvas_slot();
    assert!(!std::sync::Arc::ptr_eq(&slot.gpu_block_wires, &sheet.kept));
    assert_eq!(
        std::sync::Arc::strong_count(&sheet.kept),
        1,
        "its uploads are gone"
    );
    assert!(slot.cached_text_source.is_none());
    assert!(!slot.targets_released);
    assert_eq!(
        sheet.on_canvas_slot().alloc_size,
        Size::new(512, 512),
        "the drawn viewport stays reserved under pressure"
    );
    sheet.assert_no_validation_errors();
}

/// Parked owners keep their arenas. Ranked with the other slots for the
/// kept-arena seats, four of them would take every seat from the slot that
/// lends its arena to the sheet's drawn viewports (the Model view's while a
/// sheet is shown): that slot would be released, and the first viewport drawn
/// would build the arena again (~200 ms) for the others to borrow. They have
/// as many seats of their own. All of them give back their render targets,
/// which are quick to make again.
#[test]
#[ignore = "requires a GPU adapter"]
fn off_canvas_owners_have_kept_arena_seats_of_their_own() {
    const DRAWN: u64 = 10;
    const LENDER: u64 = 20;
    const OLDEST: u64 = 30;
    const OWNERS: [u64; 4] = [31, 32, 33, 34];
    let (device, queue) = test_device();
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut pipeline = test_multi_pipeline(&device, &queue);
    // The lender is drawn once, two owners one frame later, the oldest owner
    // one frame after them and the four others one frame after that: the
    // oldest is neither the first nor the last of their slots, so only the
    // order of use tells it from the others.
    let lender = claim_slots(&mut pipeline, &device, &queue, &[DRAWN, LENDER])[1];
    pipeline
        .frame_rendered
        .store(true, std::sync::atomic::Ordering::Relaxed);
    claim_slots(
        &mut pipeline,
        &device,
        &queue,
        &[DRAWN, OWNERS[0], OWNERS[1]],
    );
    pipeline
        .frame_rendered
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let oldest = claim_slots(&mut pipeline, &device, &queue, &[DRAWN, OLDEST])[1];
    pipeline
        .frame_rendered
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let ids: Vec<u64> = std::iter::once(DRAWN).chain(OWNERS).collect();
    let owners = claim_slots(&mut pipeline, &device, &queue, &ids)[1..].to_vec();
    let line = WireModel::solid(
        "1".to_string(),
        vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
        [1.0; 4],
        false,
    );
    let depth: crate::scene::slot_table::DrawDepthMap = crate::scene::slot_table::DrawDepthMap::default();
    for &slot in [lender, oldest].iter().chain(&owners) {
        let arena =
            wire_arena::PersistentWireArena::build(&device, &queue, &[&line], &depth, None, false);
        pipeline.inners[slot].wire_arena = Some(arena.expect("an arena of one line"));
    }
    for &slot in std::iter::once(&oldest).chain(&owners) {
        pipeline.inners[slot].ensure_depth_texture(&device, Size::new(512, 512));
    }

    let listed: Vec<u64> = std::iter::once(OLDEST).chain(OWNERS).collect();
    for frame in 1..=SLOT_IDLE_FRAMES + 6 {
        assert_eq!(
            idle_frame(&mut pipeline, &device, &queue, &[DRAWN], &listed, false),
            0,
            "frame {frame}: nothing is released while the sheet is navigated"
        );
    }
    assert!(
        pipeline.inners[lender].wire_arena.is_some(),
        "the lending slot keeps its seat and its arena"
    );
    for &slot in &owners {
        let owner = &pipeline.inners[slot];
        assert!(
            owner.wire_arena.is_some(),
            "an off-canvas owner keeps its arena"
        );
        assert!(
            owner.targets_released && owner.alloc_size == Size::new(0, 0),
            "and gives back only its targets"
        );
    }
    let oldest = &pipeline.inners[oldest];
    assert!(oldest.wire_arena.is_some(), "the fifth keeps its arena");
    assert!(
        oldest.targets_released && oldest.alloc_size == Size::new(0, 0),
        "and gives back only its targets"
    );
    queue.submit([]);
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    assert!(
        block_on(validation.pop()).is_none(),
        "GPU validation failed"
    );
}

#[test]
#[ignore = "requires a GPU adapter"]
fn stubbed_block_text_uploads_one_geometry_for_two_placements() {
    use crate::display::instance_model::{stub_wire, RenderInstance};
    use std::sync::Arc;

    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("GPU adapter");
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .expect("GPU device");
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);

    let mut leaf = WireModel::default();
    leaf.render_instance = Some(Box::new(RenderInstance {
        source_id: 1,
        translation: [0.0; 3],
    }));
    leaf.text_verts = vec![bytemuck::Zeroable::zeroed(); 4];
    let source = Arc::new(vec![leaf]);
    let first = stub_wire(Arc::clone(&source), [0.0, 0.0, 1.0, 1.0], [0.0; 3], 0.0);
    let second = stub_wire(source, [0.0, 0.0, 1.0, 1.0], [1.0, 2.0, 0.0], 0.0);

    let uploaded = text_gpu::upload_block_vertices(
        &device, &queue, &[first, second], &Default::default(),
    );
    assert_eq!(uploaded.len(), 1);
    assert_eq!(uploaded[0].draws, [(0..1, 0..2)]);
    assert!(block_on(validation.pop()).is_none());
}

/// A large buffer is written page by page: whole pages and a last one that is
/// not full arrive as they were given.
#[test]
#[ignore = "requires a GPU adapter"]
fn a_buffer_written_page_by_page_arrives_whole() {
    let (device, queue) = test_device();
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let expected: Vec<u8> = (0..5 * 4096 + 60).map(|at| (at / 7 + at / 4096) as u8).collect();
    let buffer = gpu_upload::upload_bytes(
        &device, &queue, "pages", &expected, 4,
        wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_SRC,
    );

    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("pages readback"),
        size: buffer.size(),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_buffer_to_buffer(&buffer, 0, &readback, 0, buffer.size());
    queue.submit([encoder.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    readback.slice(..).map_async(wgpu::MapMode::Read, move |result| tx.send(result).unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    rx.recv().unwrap().unwrap();
    assert!(readback.slice(..).get_mapped_range().to_vec() == expected);
    assert!(block_on(validation.pop()).is_none());
}

/// Headless captures in a row, one per drawing that stays open (the layouts
/// of a sheet set): the GUI frees a slot when its drawing closes or after it
/// sits idle for some frames, and a capture has neither, so every capture
/// kept its render targets and raster tiles until the device ran out of
/// memory. After `release_after_capture` nothing of a capture stays on the
/// device, the slots do not grow, and a drawing captured again draws what it
/// drew the first time.
#[test]
#[ignore = "requires a GPU adapter"]
fn headless_captures_in_a_row_keep_nothing_between_them() {
    use crate::scene::model::image_model::{ImageModel, ImageQuadVertex};
    use document::entities::{Face3D, ViewportRenderMode};
    use document::types::Vector3;

    let (device, queue) = test_device();
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let mut pipeline =
        MultiPipeline::new_headless(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
    // A released slot holds the smallest targets the rounding allows
    // (128 x 128, about 0.6 MiB); that is all a capture may leave a slot.
    const RELEASED_SLOT_TARGETS: u64 = 1 << 20;

    // Drawings that stay open while they are captured, one after another.
    const DRAWINGS: usize = 6;
    let scenes: Vec<crate::scene::Scene> = (0..DRAWINGS)
        .map(|n| {
            let mut scene = crate::scene::Scene::new();
            let x = n as f64 * 5.0;
            scene.add_entity(document::EntityType::Face3D(Box::new(Face3D::new(
                Vector3::new(x, 0.0, 0.0),
                Vector3::new(x + 10.0, 0.0, 0.0),
                Vector3::new(x + 10.0, 10.0, 0.0),
                Vector3::new(x, 10.0, 0.0),
            ))));
            scene.view_state.camera.borrow_mut().fit_to_bounds(
                glam::Vec3::new(-10.0, -10.0, -1.0),
                glam::Vec3::new(50.0, 50.0, 1.0),
                1.0,
            );
            scene
        })
        .collect();
    let side = OFFSCREEN_SIDE as f32;
    let frame = |scene: &crate::scene::Scene| {
        scene.build_viewports(
            iced::Rectangle::with_size(iced::Size::new(side, side)),
            ViewportRenderMode::GouraudShadedWithEdges,
            None,
            false,
            false,
            [1.0; 4],
        )
    };
    // An ortho photo on the sheet: its pixels live as long as the drawing.
    let pixels = std::sync::Arc::new(vec![180u8; 64 * 64 * 4]);
    let corners = [
        [0.0, 0.0, 0.0],
        [10.0, 0.0, 0.0],
        [10.0, 10.0, 0.0],
        [0.0, 10.0, 0.0],
    ];
    let uv = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
    let photo = ImageModel {
        render_instance: None,
        entity: None,
        file_path: "orto.png".into(),
        pixels: std::sync::Arc::clone(&pixels),
        width: 64,
        height: 64,
        opacity: 1.0,
        corners,
        corners_low: [[0.0; 3]; 4],
        draw_depth: 0.5,
        backdrop: false,
        verts: [0, 1, 2, 0, 2, 3]
            .map(|i| ImageQuadVertex {
                pos: corners[i],
                uv: uv[i],
                pos_low: [0.0; 3],
            })
            .to_vec(),
        pixelated: false,
        use_alpha: false,
        cuts: Vec::new(),
        turned_cuts: Vec::new(),
        atlas: None,
    };

    let mut first_draws = Vec::new();
    for scene in &scenes {
        let shown = frame(scene);
        first_draws.push(draw_offscreen(&device, &queue, &mut pipeline, &shown));
        let slot = pipeline.slot_by_instance[&shown.viewports[0].instance_id];
        pipeline.inners[slot].upload_images(&device, &queue, std::slice::from_ref(&photo));
        let live = pipeline.gpu_live_bytes();
        let drawn_targets = live.render_targets;
        assert!(drawn_targets > 0, "the capture drew into its slot");
        assert!(
            image_gpu::tile_cache_len() > 0,
            "the photo is on the device"
        );

        pipeline.release_after_capture(&device);
        let live = pipeline.gpu_live_bytes();
        assert!(
            live.render_targets < drawn_targets
                && live.render_targets <= RELEASED_SLOT_TARGETS * pipeline.inners.len() as u64,
            "no render target of the capture's size outlives it ({} bytes)",
            live.render_targets
        );
        assert_eq!(live.images, 0, "no raster outlives its capture");
        assert_eq!(live.wire_arena, 0, "no wire arena outlives its capture");
        assert_eq!(
            image_gpu::tile_cache_len(),
            0,
            "no tile outlives its capture"
        );
        assert!(pipeline.slot_by_instance.is_empty());
    }
    assert_eq!(
        pipeline.inners.len(),
        1,
        "captures one after another reuse one slot"
    );

    // The first drawing again: drawn from scratch, the same as the first time.
    let again = draw_offscreen(&device, &queue, &mut pipeline, &frame(&scenes[0]));
    assert!(
        again == first_draws[0],
        "a released pipeline draws a drawing as it drew it before"
    );
    pipeline.release_after_capture(&device);

    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    assert!(
        block_on(validation.pop()).is_none(),
        "GPU validation failed"
    );
}

/// While the view zooms, the outlines drawn last stay until a thread has found those of the new
/// zoom; at rest they are what a view opened there gets.
#[test]
#[ignore = "requires a GPU adapter"]
fn a_zoom_keeps_the_outlines_until_the_new_ones_are_found() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("GPU adapter");
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .expect("GPU device");
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let new = || Pipeline::new(&device, &queue, wgpu::TextureFormat::Bgra8UnormSrgb);

    let body = ocs_solid::model::make_sphere([0.0; 3], 10.0).unwrap();
    let mesh = crate::scene::model::solid_model::tessellate(
        &body,
        crate::scene::model::solid_model::DisplayTolerance::new(0.05),
    )
    .unwrap();
    let mut sphere = MeshLodSet::from_single(MeshModel {
        name: "7".to_owned(),
        verts: mesh.positions.iter().map(|p| p.map(|v| v as f32)).collect(),
        verts_low: Vec::new(),
        normals: mesh.normals.iter().map(|n| n.map(|v| v as f32)).collect(),
        indices: mesh.triangles.iter().flat_map(|t| t.map(|i| i as u32)).collect(),
        triangle_material_handles: Vec::new(),
        triangle_colors: Vec::new(),
        color: [1.0; 4],
        selected: false,
    });
    sphere.curved_gens = vec![crate::scene::model::mesh_model::CurvedGen {
        source: crate::scene::model::silhouette::SilhouetteSource::of_mesh(
            &mesh.positions,
            &mesh.normals,
            &mesh.triangles,
            &mesh.triangle_faces,
        ),
    }]
    .into();
    sphere.world_aabb = [-10.0, -10.0, 10.0, 10.0];
    sphere.z_aabb = [-10.0, 10.0];
    let sets = [std::sync::Arc::new(sphere)];

    // A view of `height` units along `toward`.
    let update = |pipeline: &mut Pipeline, height: f32, toward: glam::Vec3, later: bool| {
        let half = height * 0.5;
        let view = glam::camera::rh::proj::directx::orthographic(-half, half, -half, half, -1e4, 1e4)
            * glam::Mat4::from_quat(glam::Quat::from_rotation_arc(toward, glam::Vec3::NEG_Z));
        let min_size = silhouette_min_size(height / 1000.0, &view);
        let region = SilhouetteRegion::new(&view, glam::DVec3::ZERO);
        let key = (1, 1, toward.to_array().map(f32::to_bits), min_size.to_bits(), SilhouetteRegion::key(region), true);
        pipeline.update_silhouettes(&device, &queue, &sets, key, toward, min_size, region, later);
    };
    let drawn = |pipeline: &Pipeline| -> Vec<u32> {
        pipeline.silhouette_chunks.iter().map(|chunk| chunk.vertices.len() as u32).collect()
    };
    let opened = |height: f32, toward: glam::Vec3| {
        let mut pipeline = new();
        update(&mut pipeline, height, toward, false);
        assert!(!drawn(&pipeline).is_empty(), "an outline at {height}");
        drawn(&pipeline)
    };
    let (down, aside) = (glam::Vec3::NEG_Z, glam::Vec3::new(0.6, 0.0, -0.8));
    let (far, near) = (opened(4000.0, down), opened(40.0, down));
    assert_ne!(far, near, "the zoom shows in the outline");

    let mut pipeline = new();
    update(&mut pipeline, 4000.0, down, true);
    assert_eq!(drawn(&pipeline), far, "the first outlines are waited for");
    pipeline.silhouettes_slow = true;
    update(&mut pipeline, 40.0, down, true);
    assert_eq!(drawn(&pipeline), far, "the zoom keeps them");
    assert!(pipeline.silhouette_job.is_some() && silhouettes_pending());
    let found = |pipeline: &Pipeline| {
        while !pipeline.silhouettes_due() {
            std::thread::yield_now();
        }
    };
    found(&pipeline);
    update(&mut pipeline, 40.0, down, true);
    assert_eq!(drawn(&pipeline), near, "found, they are drawn");
    assert!(pipeline.silhouette_job.is_none() && !pipeline.silhouettes_due());

    // Where they are found at once, a zoom shows them in its own frame.
    let mut quick = new();
    update(&mut quick, 4000.0, down, true);
    quick.silhouettes_slow = false;
    update(&mut quick, 40.0, down, true);
    assert_eq!(drawn(&quick), near);

    // A zoom that turns back keeps the outlines it had.
    update(&mut pipeline, 4000.0, down, true);
    found(&pipeline);
    update(&mut pipeline, 40.0, down, true);
    assert_eq!(drawn(&pipeline), near);
    assert!(pipeline.silhouette_job.is_none());

    // A turn draws outlines of its own direction at once, those of its zoom once found.
    update(&mut pipeline, 4000.0, down, true);
    update(&mut pipeline, 4000.0, aside, true);
    assert_eq!(pipeline.silhouette_key.2, aside.to_array().map(f32::to_bits));
    while pipeline.silhouette_job.is_some() {
        found(&pipeline);
        update(&mut pipeline, 4000.0, aside, true);
    }
    assert_eq!(drawn(&pipeline), opened(4000.0, aside));

    // A picture, drawn once, waits for its own.
    update(&mut pipeline, 40.0, aside, false);
    assert_eq!(drawn(&pipeline), opened(40.0, aside));

    queue.submit([]);
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    assert!(block_on(validation.pop()).is_none(), "GPU validation failed");
}

/// Stage-A equivalence: the GPU cull logic (`cull_wire.wgsl`, simulated in
/// Rust by walking the same chunk/slab decision tree) must return exactly the
/// ranges the CPU `WireCullIndex::visible()` returns, for random slab layouts
/// and random cameras. This is the acceptance gate for the GPU-driven path.
///
/// Runs WITHOUT a GPU adapter: the WGSL logic is mirrored in Rust so a
/// mismatch surfaces as a test failure, not a GPU hang.
#[test]
fn gpu_cull_logic_matches_cpu_visible() {
    // Deterministic PRNG so a failure is reproducible.
    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            self.0
        }
        fn range(&mut self, lo: i32, hi: i32) -> i32 {
            lo + (self.next() % ((hi - lo + 1) as u64)) as i32
        }
    }
    let mut rng = Lcg(0x5EED);

    for _case in 0..64 {
        // Build random slabs: random offset runs in a 0..1000 window.
        let n_slabs = rng.range(1, 300);
        let mut inst_off = 0u32;
        let mut slabs = Vec::with_capacity(n_slabs as usize);
        for _ in 0..n_slabs {
            let inst_len = rng.range(1, 50) as u32;
            // Random world box around the origin.
            let x0 = rng.range(-200, 200) as f32;
            let y0 = rng.range(-200, 200) as f32;
            let w = rng.range(1, 100) as f32;
            let h = rng.range(1, 100) as f32;
            let z = rng.range(0, 50) as f32;
            slabs.push(wire_arena::WireCullSlab {
                inst_off,
                inst_len,
                aabb: [x0, y0, x0 + w, y0 + h],
                z: [z, z + 10.0],
            });
            inst_off += inst_len + rng.range(0, 3) as u32;
        }

        let index = wire_arena::WireCullIndex::new(slabs.iter().copied());
        let gpu = index.gpu_data();

        // Random camera: orthographic (plan) and perspective both.
        let ortho = rng.range(0, 2) == 0;
        let half = rng.range(50, 500) as f32;
        let projection = if ortho {
            glam::camera::rh::proj::directx::orthographic(-half, half, -half, half, 0.1, 1000.0)
        } else {
            glam::camera::rh::proj::directx::perspective(
                std::f32::consts::FRAC_PI_4,
                1.0,
                0.1,
                1000.0,
            )
        };
        let eye = glam::DVec3::new(
            rng.range(-50, 50) as f64,
            rng.range(-50, 50) as f64,
            if ortho { 100.0 } else { 0.0 },
        );
        let clip_w = rng.range(640, 1920) as u32;
        let clip_h = rng.range(480, 1080) as u32;

        // CPU result.
        let cpu_ranges = index.visible(projection, eye, clip_w, clip_h);

        // GPU logic, simulated: walk chunks exactly as cull_wire.wgsl does.
        let view = wire_arena::WireCullView::new(projection, eye, clip_w, clip_h);
        let mut gpu_ranges: Vec<(u32, u32)> = Vec::new();
        for chunk in &gpu.chunks {
            let chunk_bounds = wire_arena::RunBounds {
                aabb: chunk.aabb,
                z: chunk.z,
            };
            if view.offscreen(chunk_bounds) {
                continue;
            }
            if view.onscreen(chunk_bounds) {
                for r in 0..chunk.run_count {
                    let run = &gpu.runs[(chunk.run_start + r) as usize];
                    gpu_ranges.push((run.first, run.first + run.count));
                }
                continue;
            }
            // Straddling chunk: per-slab test (shader's inner loop).
            for s in 0..chunk.slab_count {
                let slab = &gpu.slabs[(chunk.slab_start + s) as usize];
                if slab.inst_len == 0 {
                    continue;
                }
                if !view.offscreen(wire_arena::RunBounds { aabb: slab.aabb, z: slab.z }) {
                    gpu_ranges.push((slab.inst_off, slab.inst_off + slab.inst_len));
                }
            }
        }

        // Semantic equivalence, not structural: the CPU path merges adjacent
        // runs and caps to 256 (draw-call optimization, may draw extra
        // instances). The GPU path emits un-merged per-slab/per-chunk runs.
        // The invariant that matters for correctness is:
        //   GPU never draws an instance the CPU culled (no false-keep / no
        //   geometry popping in)  AND  GPU keeps every instance the CPU
        //   precisely kept (no false-cull / no disappearing geometry).
        // We check the safe direction (GPU ⊆ CPU coverage) and, when the CPU
        // cap did not trigger, exact equality of merged coverage.
        let mut cpu_cov = vec![false; inst_off as usize];
        for &(s, e) in &cpu_ranges {
            for i in s..e {
                cpu_cov[i as usize] = true;
            }
        }
        let mut gpu_cov = vec![false; inst_off as usize];
        for &(s, e) in &gpu_ranges {
            for i in s..e {
                gpu_cov[i as usize] = true;
            }
        }
        // GPU ⊆ CPU: no instance drawn by GPU that CPU culled (false-keep).
        let false_keep = gpu_cov
            .iter()
            .zip(&cpu_cov)
            .filter(|(g, c)| **g && !**c)
            .count();
        assert_eq!(
            false_keep, 0,
            "GPU draws instances CPU culled (false-keep): {false_keep}, \
             case {_case}, ortho={ortho}, eye={eye:?}, clip={clip_w}x{clip_h}, \
             n_slabs={n_slabs}"
        );

        // When the CPU cap did NOT trigger (≤256 merged runs), the merged GPU
        // coverage must equal CPU coverage exactly (no false-cull either).
        if cpu_ranges.len() <= 256 {
            let false_cull = cpu_cov
                .iter()
                .zip(&gpu_cov)
                .filter(|(c, g)| **c && !**g)
                .count();
            assert_eq!(
                false_cull, 0,
                "GPU culls instances CPU keeps (false-cull): {false_cull}, \
                 case {_case}, ortho={ortho}, eye={eye:?}, clip={clip_w}x{clip_h}, \
                 n_slabs={n_slabs}"
            );
        }
    }
}
