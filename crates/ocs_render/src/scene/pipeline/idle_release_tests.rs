//! What a slot nobody drew gives back: everything, only its render targets
//! (soon after it stops drawing, and for good while it is a viewport of the
//! layout on screen that is off the canvas), or nothing.

use super::{idle_release, IdleRelease};

#[test]
fn a_model_visit_expires_by_frame_or_time_and_never_follows_a_recycled_slot() {
    use std::time::Duration;

    let visit = super::ViewVisit {
        slot: 1,
        instance: 42,
        drawn: iced::time::Instant::now(),
    };
    let short = Duration::from_millis(500);
    for idle in super::URGENT_IDLE_FRAMES..super::BUDGET_INTERVAL {
        assert!(visit.recent(42, idle, short));
        assert!(!visit.recent(43, idle, short));
    }
    assert!(!visit.recent(42, 1, short));
    assert!(!visit.recent(42, super::BUDGET_INTERVAL, short));
    assert!(!visit.recent(42, 2, Duration::from_secs(4)));
}

#[test]
fn a_quick_return_is_only_for_large_blocks_and_charges_all_private_uploads() {
    use super::{recent_uploads_fit, GpuLiveBytes};

    let mut bytes = GpuLiveBytes {
        block_geometry: 64 << 20,
        images: 32 << 20,
        render_targets: 80 << 20,
        shadow: 16 << 20,
        ..Default::default()
    };
    assert!(recent_uploads_fit(bytes, 96 << 20));
    assert!(!recent_uploads_fit(bytes, 0));
    bytes.meshes = 1;
    assert!(!recent_uploads_fit(bytes, 96 << 20));
    bytes.block_geometry = 1 << 20;
    assert!(!recent_uploads_fit(bytes, 512 << 20));
    bytes.block_geometry = 512 << 20;
    assert!(!recent_uploads_fit(bytes, u64::MAX));
}

#[test]
#[ignore = "requires a GPU adapter"]
fn a_model_return_only_tracks_the_same_open_scene_and_yields_to_device_pressure() {
    use super::MultiPipeline;
    use iced::wgpu;
    use std::sync::Arc;

    let (device, queue) = super::gpu_tests::test_device();
    let mut pipeline = <MultiPipeline as iced::widget::shader::Pipeline>::new(
        &device,
        &queue,
        wgpu::TextureFormat::Bgra8UnormSrgb,
    );
    let slots = pipeline.resolve_slots(&device, &queue, &[11, 12]);
    let (model, sheet) = (slots[0], slots[1]);
    let owner = Arc::new(());
    let other = Arc::new(());
    pipeline.inners[model].slot_id = 11;
    pipeline.inners[sheet].slot_id = 12;
    pipeline.inners[model].slot_owner = Arc::downgrade(&owner);
    pipeline.inners[sheet].slot_owner = Arc::downgrade(&other);
    pipeline.note_model_slot(model);
    pipeline.slot_clock += 3;
    assert_eq!(pipeline.recent_view(&[sheet]), None);
    pipeline.inners[sheet].slot_owner = Arc::downgrade(&owner);
    assert_eq!(pipeline.recent_view(&[sheet]), Some(model));
    assert_eq!(pipeline.recent_view(&[sheet, model]), None);
    pipeline.inners[model].targets_released = true;
    pipeline.deferred_view = Some(model);
    assert_eq!(pipeline.release_idle_slots(&device, &[sheet], true), 1);
    assert!(pipeline.deferred_view.is_none());
    drop(owner);
    assert_eq!(pipeline.recent_view(&[sheet]), None);
}

#[test]
fn a_layout_return_cannot_spend_the_ram_reserve_or_exceed_the_gpu_budget() {
    use super::layout_return_budget;
    let gib = 1u64 << 30;
    let ram = 32 * gib;
    let budget = 512 << 20;
    assert_eq!(layout_return_budget(budget, ram, None), 0);
    assert_eq!(layout_return_budget(budget, 0, Some(4 * gib)), 0);
    assert_eq!(layout_return_budget(budget, ram, Some(2 * gib)), 0);
    assert_eq!(
        layout_return_budget(budget, ram, Some(5 * gib / 2)),
        gib / 4
    );
    assert_eq!(layout_return_budget(budget, ram, Some(6 * gib)), budget);
    assert_eq!(layout_return_budget(0, ram, Some(6 * gib)), 0);
}

#[test]
#[ignore = "requires a GPU adapter"]
fn only_the_last_single_viewport_can_return_from_its_own_model() {
    use super::MultiPipeline;
    use iced::wgpu;
    use std::sync::Arc;

    let (device, queue) = super::gpu_tests::test_device();
    let mut pipeline = <MultiPipeline as iced::widget::shader::Pipeline>::new(
        &device,
        &queue,
        wgpu::TextureFormat::Bgra8UnormSrgb,
    );
    let slots = pipeline.resolve_slots(&device, &queue, &[11, 12, 13]);
    let (model, viewport, sheet) = (slots[0], slots[1], slots[2]);
    let owner = Arc::new(());
    for (slot, id) in slots.into_iter().zip([11, 12, 13]) {
        pipeline.inners[slot].slot_id = id;
        pipeline.inners[slot].slot_owner = Arc::downgrade(&owner);
    }
    pipeline.note_layout_slot(Some(viewport));
    pipeline.slot_clock += 3;
    pipeline.note_model_slot(model);
    assert_eq!(pipeline.recent_view(&[model]), Some(viewport));
    assert_eq!(pipeline.recent_view(&[model, sheet]), None);
    pipeline.inners[viewport].slot_id = 14;
    assert_eq!(pipeline.recent_view(&[model]), None);
    pipeline.note_layout_slot(Some(viewport));
    let other = Arc::new(());
    pipeline.inners[model].slot_owner = Arc::downgrade(&other);
    assert_eq!(pipeline.recent_view(&[model]), None);
    pipeline.inners[model].slot_owner = Arc::downgrade(&owner);
    pipeline.note_layout_slot(None);
    assert_eq!(pipeline.recent_view(&[model]), None);
}

#[test]
#[ignore = "requires a GPU adapter"]
fn a_borrower_can_hide_a_reference_without_copying_or_changing_the_base_geometry() {
    use super::{wire_gpu::BlockRef, MultiPipeline};
    use crate::scene::model::{instance_model::RenderInstance, wire_model::WireModel};
    use iced::wgpu;
    use std::sync::Arc;

    let (device, queue) = super::gpu_tests::test_device();
    let mut pipeline = <MultiPipeline as iced::widget::shader::Pipeline>::new(
        &device,
        &queue,
        wgpu::TextureFormat::Bgra8UnormSrgb,
    );
    let slots = pipeline.resolve_slots(&device, &queue, &[11, 12]);
    let mut wire = WireModel::solid(
        "7".to_owned(),
        vec![[0., 0., 0.], [1., 1., 0.]],
        [1.; 4],
        false,
    );
    wire.render_instance = Some(Box::new(RenderInstance {
        source_id: 7,
        translation: [0.; 3],
    }));
    let mut depths = crate::scene::slot_table::DrawDepthMap::default();
    depths.insert(7, [0.3, 0.01]);
    let owner = &mut pipeline.inners[slots[0]];
    let (blocks, tracked) = owner.upload_block_wires_tracked(
        &device,
        &queue,
        &[BlockRef::from(&wire)],
        &depths,
        &mut pipeline.block_geometry,
    );
    owner.gpu_block_wires = Arc::new(blocks);
    owner.record_analytic_slots(tracked, vec![], vec![], 3);
    owner.analytic_key = 20;
    owner.partition_depth_generation = 3;
    assert!(owner.copy_base_placements(&device, &queue, 19, 3).is_none());
    assert!(owner.copy_base_placements(&device, &queue, 20, 2).is_none());
    owner.analytic_own = true;
    assert!(owner.copy_base_placements(&device, &queue, 20, 3).is_none());
    owner.analytic_own = false;
    let copy = owner.copy_base_placements(&device, &queue, 20, 3).unwrap();
    let original = Arc::clone(&owner.gpu_block_wires[0].arena);
    let target = &mut pipeline.inners[slots[1]];
    target.install_analytic_copy(copy);
    let placed = &target.gpu_block_wires[0].arena;
    assert_eq!(original.vertex_buffer, placed.vertex_buffer);
    assert_ne!(original.instance_buffer, placed.instance_buffer);
    let hidden = [document::Handle::new(7)].into_iter().collect();
    assert_eq!(target.hide_analytic(&queue, &hidden), Ok(1));
    assert!(pipeline.inners[slots[0]].analytic_slots.is_some());
}

#[test]
fn what_an_idle_slot_gives_back() {
    use IdleRelease::{Everything, Keep, Targets};
    // (idle frames, urgent, off canvas, holds targets, holds uploads, expected, why)
    let cases = [
        (1, false, false, true, true, Keep, "a sibling widget may still draw it"),
        (2, false, false, true, true, Targets, "render targets go after two frames"),
        (63, false, false, true, true, Targets, "render targets go before the uploads"),
        (63, false, false, false, true, Keep, "parked, uploads not idle long enough"),
        (
            64,
            false,
            false,
            true,
            false,
            Everything,
            "released as before",
        ),
        (
            64,
            false,
            false,
            false,
            true,
            Everything,
            "a parked slot whose layout was left",
        ),
        (64, false, false, false, false, Keep, "nothing to give back"),
        (
            64,
            false,
            true,
            true,
            true,
            Targets,
            "off the canvas, device healthy",
        ),
        (64, false, true, false, true, Keep, "already parked"),
        (
            500,
            false,
            true,
            false,
            true,
            Keep,
            "parked and still off the canvas",
        ),
        (
            1,
            true,
            true,
            true,
            true,
            Keep,
            "a sibling widget may still draw it",
        ),
        (
            2,
            true,
            true,
            true,
            true,
            Everything,
            "memory pressure ignores the canvas",
        ),
        (
            2,
            true,
            false,
            false,
            true,
            Everything,
            "a parked slot under pressure",
        ),
        (2, true, false, false, false, Keep, "nothing to give back"),
    ];
    for (idle, urgent, off_canvas, targets, uploads, expected, why) in cases {
        assert_eq!(
            idle_release(idle, urgent, off_canvas, targets, uploads),
            expected,
            "idle {idle}, urgent {urgent}, off canvas {off_canvas}, targets {targets}, uploads {uploads}: {why}",
        );
    }
}
