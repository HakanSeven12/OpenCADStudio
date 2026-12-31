//! What a plan view uploads: the overlay window, its order and its images.

use super::*;

pub(super) fn plan_for_upload_test() -> ViewportInstance {
    let mut view = ViewportInstance {
        handle: Handle::NULL,
        tile_idx: Some(0),
        screen_rect: Rectangle::with_size(Size::new(1000., 1000.)),
        camera: Camera::default(),
        render_mode: document::entities::ViewportRenderMode::Wireframe2D,
        active: true,
        grid_on: false,
        spacing: crate::scene::ViewSpacing::default(),
        paper_sheet: false,
        sheet_over: false,
    };
    view.camera.target = glam::DVec3::ZERO;
    view.camera.rotation = glam::Quat::IDENTITY;
    view.camera.projection = super::super::camera::Projection::Orthographic;
    view.camera.distance = 50. / (view.camera.fov_y * 0.5).tan();
    view
}

#[test]
fn raster_uploads_follow_the_view_and_the_source_without_dropping_crossing_images() {
    use crate::scene::model::instance_model::RenderInstance;
    let scene = Scene::new();
    let mut view = plan_for_upload_test();
    let tile = |x: f64| {
        let mut image = ImageModel::from_rgba_rect(
            vec![0; 2048 * 1024 * 4],
            2048,
            1024,
            [x, -200., x + 400., 200.],
        )
        .unwrap();
        image.pixelated = true;
        image
    };
    let here = tile(-200.);
    let there = tile(900.);
    let source = Arc::new(vec![here.clone(), there.clone()]);
    let select = |view: &ViewportInstance, source: &Arc<Vec<ImageModel>>| {
        scene.plan_images_for_view(view, Arc::clone(source))
    };
    let first = select(&view, &source);
    assert_eq!(first.len(), 1);
    assert!(Arc::ptr_eq(&first[0].pixels, &here.pixels));
    view.camera.target.x = 10.;
    assert!(Arc::ptr_eq(&first, &select(&view, &source)));
    view.camera.target.x = 1000.;
    let next = select(&view, &source);
    assert_eq!(next.len(), 1);
    assert!(Arc::ptr_eq(&next[0].pixels, &there.pixels));
    let replaced = Arc::new(vec![here.clone()]);
    assert!(select(&view, &replaced).is_empty());

    let mut pair = vec![here.clone(), here];
    pair[0].render_instance = Some(RenderInstance {
        source_id: 1,
        translation: [0.; 3],
    });
    pair[1].render_instance = Some(RenderInstance {
        source_id: 1,
        translation: [1100., 0., 0.],
    });
    for vertex in &mut pair[1].verts {
        vertex.pos[0] += 1100.;
    }
    assert_eq!(select(&view, &Arc::new(pair)).len(), 2);
    view.camera.projection = super::super::camera::Projection::Perspective;
    assert!(Arc::ptr_eq(&select(&view, &source), &source));
}

#[test]
fn smooth_layout_rasters_follow_the_view_without_changing_the_sampler() {
    use document::entities::RasterImage;
    use document::types::Vector3;

    let mut scene = Scene::new();
    let raster = RasterImage::with_size("", Vector3::ZERO, 2048., 1024., 1., 1.);
    let handle = scene.add_entity(EntityType::RasterImage(Box::new(raster)));
    let mut view = plan_for_upload_test();
    view.tile_idx = None;
    let mut smooth = ImageModel::from_rgba_rect(
        vec![0; 2048 * 1024 * 4],
        2048,
        1024,
        [900., -50., 1100., 50.],
    )
    .unwrap();
    smooth.pixelated = false;
    let underlay = smooth.clone();
    smooth.entity = Some(handle);
    let source = Arc::new(vec![underlay, smooth]);
    let select = |view: &ViewportInstance| scene.plan_images_for_view(view, Arc::clone(&source));
    let far = select(&view);
    assert_eq!(far.len(), 1);
    assert_eq!(far[0].entity, None);
    view.camera.target.x = 1000.;
    let near = select(&view);
    assert_eq!(near.len(), 2);
    assert_eq!(near[1].entity, Some(handle));
    assert!(!near[1].pixelated);
    view.camera.target.x = 0.;
    view.paper_sheet = true;
    assert!(Arc::ptr_eq(&select(&view), &source));
}

#[test]
fn refedit_plan_keeps_annotation_order_and_reuses_the_base_across_pans() {
    use document::entities::{Insert, Line};
    use document::types::Vector3;

    let mut scene = Scene::new();
    let line = || EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0)));
    scene.define_block_raw("Site", Vector3::ZERO, vec![line()]);
    scene.session.document.block_records.get_mut("Site").unwrap().flags.is_xref = true;
    scene.display_settings.display_options.xref = 50;
    let root = scene.add_entity(EntityType::Insert(Box::new(Insert::new("Site", Vector3::ZERO))));
    let background = scene.add_entity(EntityType::Insert(Box::new(Insert::new("Site", Vector3::ZERO))));
    let host = scene.add_entity(line());
    let member = scene.add_entity(line());
    let label = document::entities::MText {
        is_annotative: true,
        ..Default::default()
    };
    scene.define_block_raw("Label", Vector3::ZERO, vec![EntityType::MText(Box::new(label))]);
    let symbol = scene.add_entity(EntityType::Insert(Box::new(Insert::new("Label", Vector3::ZERO))));
    scene.set_refedit_hidden(Some(root));
    scene.begin_refedit_display([member, symbol].into_iter().collect(), Vec::new());
    scene.invalidate_dependency_index();

    let wire = |handle: Handle, x: f32| {
        let mut wire = WireModel::solid(
            handle.value().to_string(), vec![[x, 0., 0.], [x + 1., 0., 0.]], [1.; 4], false,
        );
        wire.aabb = [x, 0., x + 1., 0.];
        wire
    };
    let mut wires = vec![wire(background, 1000.); 8192];
    wires.push(wire(background, 0.));
    wires.push(wire(symbol, 1.));
    wires.push(wire(host, 0.));
    wires.push(wire(member, 1000.));
    let mut wires = Arc::new(wires);
    let mut view = plan_for_upload_test();
    let source = crate::scene::WIRE_CONTENT_GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let first = scene.view_arena_base(&view, &wires, source, &Default::default(), &Default::default(), false).unwrap();
    let base = first.wires.upgrade().unwrap();
    assert_eq!(base.len(), 2);
    assert_eq!(Scene::handle_from_wire_name(&base[0].name), Some(host));
    assert_eq!(Scene::handle_from_wire_name(&base[1].name), Some(member));
    assert_eq!(first.overlay.len(), 2);
    assert_eq!(Scene::handle_from_wire_name(&first.overlay[0].name), Some(background));
    assert_eq!(Scene::handle_from_wire_name(&first.overlay[1].name), Some(symbol));
    assert!(scene.caches.dependency_index_cache.borrow().is_none());
    view.camera.target.x = 1000.;
    let panned = scene.view_arena_base(&view, &wires, source, &Default::default(), &Default::default(), false).unwrap();
    assert!(Arc::ptr_eq(&base, &panned.wires.upgrade().unwrap()));
    assert_eq!(panned.overlay.len(), 8192);
    assert!(panned.overlay.iter().all(|w| w.aabb[0] == 1000.));

    *Arc::make_mut(&mut wires).last_mut().unwrap() = wire(member, 1003.);
    let edited = crate::scene::WIRE_CONTENT_GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let next = scene.view_arena_base(&view, &wires, edited, &Default::default(), &Default::default(), false).unwrap();
    assert_ne!(first.content_id, next.content_id);
    assert_eq!(next.wires.upgrade().unwrap()[1].aabb[0], 1003.);
    let (_, _, reached) = scene.model_base_wires(None).unwrap();
    for handle in [background, host, symbol, member] {
        assert_eq!(reached.contains(&handle), handle == background || handle == symbol);
    }
    scene.set_refedit_keep(None);
    assert!(scene.caches.refedit_base.borrow().is_none());
}

#[test]
fn a_window_reuses_unchanged_chunks_without_shifting_their_wire_order() {
    if cfg!(target_arch = "wasm32") || Scene::low_memory_viewing() {
        return;
    }
    let mut view = plan_for_upload_test();
    let left = WireModel {
        aabb: [0., 0., 1., 1.],
        ..Default::default()
    };
    let mut right = left.clone();
    right.aabb = [500., 0., 501., 1.];
    let wires = [left, right];
    let mut members = vec![0; OverlayOrder::WINDOW_CHUNK * 8];
    members[1] = 1;
    let order = OverlayOrder { shared: vec![members], own: vec![0], ..Default::default() };
    let (near, parts) = order.collect_visible(&wires, OverlayWindow::for_view(&view), &mut None, true);
    view.camera.distance *= 1000.;
    let (far, widened) = order.collect_visible(&wires, OverlayWindow::for_view(&view), &mut None, true);
    let (_, sheet) = order.visible(&wires, OverlayWindow::for_view(&view));
    assert_eq!(sheet.len(), 1);
    assert_eq!(near.len() + 1, far.len());
    // The widened window is one element over a power of two.
    assert_eq!(far.capacity(), far.len());
    assert_eq!(parts.len(), 8);
    assert_ne!(parts[0].key, widened[0].key);
    assert_eq!(parts[1].key, widened[1].key);
    assert_eq!(parts[1].range.start + 1, widened[1].range.start);
    assert_eq!(far[1].aabb[0], 500.);
    assert_eq!(widened.last().unwrap().range.end + 1, far.len());
}

#[test]
fn completing_an_overview_keeps_chunk_order_and_only_clears_a_small_remainder() {
    let count = 262_144;
    let wires = [WireModel::default(), WireModel::default(), WireModel::default()];
    let mut group = vec![0; count];
    group.insert(OverlayOrder::WINDOW_CHUNK, 1);
    let order = OverlayOrder { shared: vec![group], own: vec![2], ..Default::default() };
    let mut visible = vec![0; count];
    let mut ranges: Vec<_> = std::iter::once(0..count).collect();
    let mut omitted = vec![1; 513];
    order.complete_overview(&wires, &mut visible, &mut ranges, &mut omitted);
    assert_eq!(omitted.len(), 513);
    assert_eq!(visible.len(), count);
    omitted = vec![1, 2];
    order.complete_overview(&wires, &mut visible, &mut ranges, &mut omitted);
    assert!(omitted.is_empty());
    assert_eq!(visible.len(), count + 2);
    assert_eq!(visible[ranges[1].start], 1);
    assert_eq!(ranges.last().unwrap().end, count + 1);
    assert_eq!(visible[count + 1], 2);
}

#[test]
fn only_an_exact_complete_order_skips_a_new_visibility_job() {
    let source = Arc::new(vec![WireModel::default()]);
    let mut order = WindowOrder {
        source: Arc::downgrade(&source),
        slots: Arc::new(OverlayOrder { own: vec![0], ..Default::default() }),
        omitted: None,
    };
    assert!(!order.complete_for(&source));
    order.omitted = Some(vec![0]);
    assert!(!order.complete_for(&source));
    order.omitted = Some(Vec::new());
    assert!(order.complete_for(&source));
    assert!(!order.complete_for(&Arc::new(source.as_ref().clone())));
}

#[test]
fn a_window_keeps_an_overview_only_while_every_omitted_wire_is_outside() {
    let mut view = plan_for_upload_test();
    let far = WireModel {
        aabb: [500.0, 0.0, 501.0, 1.0],
        ..Default::default()
    };
    let wires = Arc::new(vec![WireModel::default(), far]);
    let slots = Scene::new().overlay_order(&wires, |_| true);
    let mut omitted = Some(Vec::new());
    let window = OverlayWindow::for_view(&view).unwrap();
    slots.collect_visible(&wires, Some(window), &mut omitted, false);
    assert_eq!(omitted.as_deref(), Some([1].as_slice()));
    let order = WindowOrder { source: Arc::downgrade(&wires), slots: Arc::new(slots), omitted };
    view.camera.target.x = 100.0;
    let next = OverlayWindow::for_view(&view).unwrap();
    assert!(!window.padded().covers(next));
    assert!(order.covers(&wires, next));
    assert!(!order.covers(&Arc::new(wires.as_ref().clone()), next));
    view.camera.target.x = 500.0;
    assert!(!order.covers(&wires, OverlayWindow::for_view(&view).unwrap()));
}

#[test]
fn a_large_plan_only_uploads_nearby_overlay_wires_in_drawing_order() {
    let scene = Scene::new();
    let mut view = plan_for_upload_test();
    let window = OverlayWindow::for_view(&view).unwrap().padded();
    let wires: Vec<_> = (0..128 * 128)
        .map(|index| {
            let x = (index % 128 - 64) as f32 * 10. + 5.;
            let y = (index / 128 - 64) as f32 * 10. + 5.;
            WireModel {
                aabb: [x, y, x + 1., y + 1.],
                ..Default::default()
            }
        })
        .collect();
    let order = scene.overlay_order(&wires, |_| true);
    let (all, _) = order.visible(&wires, None);
    let (near, parts) = order.visible(&wires, Some(window));
    assert_eq!(all.len(), 16_384);
    assert_eq!(near.len(), 400);
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0].range, 0..400);
    let in_view = all
        .iter()
        .filter(|w| w.aabb[0].abs() < 100. && w.aabb[1].abs() < 100.);
    assert!(near.iter().map(|w| w.aabb).eq(in_view.map(|w| w.aabb)));

    view.camera.rotation = glam::Quat::from_rotation_x(0.01);
    assert!(OverlayWindow::for_view(&view).is_none());
    view.camera.rotation = glam::Quat::IDENTITY;
    view.camera.projection = super::super::camera::Projection::Perspective;
    assert!(OverlayWindow::for_view(&view).is_none());
}

#[test]
fn overlay_order_rechecks_visibility_without_regrouping_or_restoring_filtered_wires() {
    let scene = Scene::new();
    let mut view = plan_for_upload_test();
    let wires: Vec<_> = (0..4096)
        .map(|i| {
            let mut wire = WireModel::default();
            let x = if i % 2 == 0 { 0. } else { 500. };
            wire.aabb = [x, 0., x + 1., 1.];
            wire.name = i.to_string().into();
            if i < 4 {
                wire.style_mut().follows_scale = true;
            }
            wire
        })
        .collect();
    let include = |wire: &WireModel| wire.name.as_ref() != "6";
    let order = scene.overlay_order(&wires, include);
    assert_eq!(order.own, [0, 1, 2, 3]);
    assert_eq!(order.shared.len(), 1);
    for (offset, start) in [(0., 0), (500., 1), (0., 0)] {
        view.camera.target.x = offset;
        let window = OverlayWindow::for_view(&view);
        let (shown, parts) = order.visible(&wires, window);
        let expected = (4 + start..wires.len())
            .step_by(2)
            .filter(|&i| i != 6)
            .chain([start, start + 2]);
        assert!(shown.iter().map(|w| &w.name).eq(expected.map(|i| &wires[i].name)));
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].range, 0..shown.len() - 2);
    }
}
