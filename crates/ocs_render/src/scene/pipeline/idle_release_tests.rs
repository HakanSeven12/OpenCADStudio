//! What a slot nobody drew gives back: everything, only its render targets
//! (soon after it stops drawing, and for good while it is a viewport of the
//! layout on screen that is off the canvas), or nothing.

use super::{idle_release, IdleRelease};

#[test]
fn a_model_visit_expires_by_frame_or_time_and_never_follows_a_recycled_slot() {
    use std::time::Duration;

    let visit = super::ModelVisit {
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
    use super::{model_uploads_fit, GpuLiveBytes};

    let mut bytes = GpuLiveBytes {
        block_geometry: 64 << 20,
        images: 32 << 20,
        render_targets: 80 << 20,
        shadow: 16 << 20,
        ..Default::default()
    };
    assert!(model_uploads_fit(bytes, 96 << 20));
    assert!(!model_uploads_fit(bytes, 0));
    bytes.meshes = 1;
    assert!(!model_uploads_fit(bytes, 96 << 20));
    bytes.block_geometry = 1 << 20;
    assert!(!model_uploads_fit(bytes, 512 << 20));
    bytes.block_geometry = 512 << 20;
    assert!(!model_uploads_fit(bytes, u64::MAX));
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
    assert_eq!(pipeline.recent_model(&[sheet]), None);
    pipeline.inners[sheet].slot_owner = Arc::downgrade(&owner);
    assert_eq!(pipeline.recent_model(&[sheet]), Some(model));
    assert_eq!(pipeline.recent_model(&[sheet, model]), None);
    pipeline.inners[model].targets_released = true;
    pipeline.deferred_model = Some(model);
    assert_eq!(pipeline.release_idle_slots(&device, &[sheet], true), 1);
    assert!(pipeline.deferred_model.is_none());
    drop(owner);
    assert_eq!(pipeline.recent_model(&[sheet]), None);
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
