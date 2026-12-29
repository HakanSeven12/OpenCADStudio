//! A view is drawn again when what it shows changes. The renderer keeps the
//! frame of a view whose signature did not change (`render_signature`), so
//! everything that only changes because the scene starts or stops
//! navigating must leave the signature alone when the view does not draw it:
//! the drawn share of point clouds (POINTCLOUDRTDENSITY) matters only to a
//! view that draws point clouds. Otherwise the frame a pan ends on is drawn
//! again, whole, once the view rests, and every view the pan does not move
//! (the other Model panes, the sheet's viewports) is drawn again when the pan
//! starts and when it stops.

use std::sync::Arc;

use document::entities::{Line, Viewport, ViewportRenderMode};
use document::types::Vector3;
use document::EntityType;

use crate::scene::model::point_cloud::{PlacedCloud, PointCloudSet, PointInstance};
use crate::scene::Scene;

const CANVAS: iced::Rectangle = iced::Rectangle {
    x: 0.0,
    y: 0.0,
    width: 1000.0,
    height: 500.0,
};

fn line(y: f64) -> EntityType {
    EntityType::Line(Line::from_points(
        Vector3::new(0.0, y, 0.0),
        Vector3::new(10.0, y, 0.0),
    ))
}

/// Four lines, fitted to the Model view, at rest.
fn model_of_lines() -> Scene {
    let mut scene = Scene::new();
    for y in 0..4 {
        scene.add_entity(line(f64::from(y)));
    }
    scene.fit_all();
    rest(&scene);
    scene
}

/// The view rests: the last camera change is older than the settle time.
fn rest(scene: &Scene) {
    let _ = scene.navigating_lod();
    scene.view_state.nav_changed_at.set(None);
    assert!(!scene.navigating_lod());
}

/// The scene navigates, for as long as the test takes.
fn moving(scene: &mut Scene) {
    scene.epochs.camera_generation += 1;
    assert!(scene.navigating_lod());
    scene.view_state.nav_changed_at.set(Some(
        iced::time::Instant::now() + std::time::Duration::from_secs(600),
    ));
    assert!(scene.navigating_lod());
}

fn frame(scene: &Scene) -> super::Primitive {
    scene.build_viewports(
        CANVAS,
        ViewportRenderMode::Wireframe2D,
        None,
        false,
        false,
        [1.0; 4],
    )
}

fn signatures(scene: &Scene) -> Vec<u64> {
    frame(scene).frame_signatures(CANVAS)
}

#[test]
fn the_frame_a_pan_ends_on_is_kept_once_the_view_rests() {
    let mut scene = model_of_lines();
    // The first frame mints content ids and fills the caches.
    let _ = signatures(&scene);
    // A pan: the camera moves and the view is drawn where it ends.
    scene.view_state.camera.borrow_mut().target += glam::DVec3::new(0.25, 0.0, 0.0);
    moving(&mut scene);
    let moved = signatures(&scene);
    rest(&scene);
    assert_eq!(
        moved,
        signatures(&scene),
        "the frame a pan ends on is drawn again once the view rests"
    );
}

#[test]
fn a_model_pane_the_pan_does_not_move_keeps_its_frame() {
    let mut scene = model_of_lines();
    scene.split_active_pane(false);
    let active = scene.view_state.active_model_tile.get();
    let other = (0..scene.view_state.model_tiles.borrow().len())
        .find(|&tile| tile != active)
        .expect("a second pane");
    let pane = iced::Rectangle {
        width: CANVAS.width * 0.5,
        ..CANVAS
    };
    let other_pane = |scene: &Scene| {
        scene
            .build_viewport_for_pane(
                pane,
                other,
                ViewportRenderMode::Wireframe2D,
                false,
                false,
                [1.0; 4],
            )
            .frame_signatures(pane)
    };
    let _ = other_pane(&scene);
    let still = other_pane(&scene);
    // The active pane pans: its live camera moves, the other keeps its own.
    scene.view_state.camera.borrow_mut().target += glam::DVec3::new(0.25, 0.0, 0.0);
    moving(&mut scene);
    assert_eq!(
        still,
        other_pane(&scene),
        "a pan in another pane draws this one again when it starts"
    );
    rest(&scene);
    assert_eq!(
        still,
        other_pane(&scene),
        "a pan in another pane draws this one again when it stops"
    );
}

/// A sheet of 120 x 60 with two viewports of 40 x 40 side by side, over the
/// four lines, all of it on the canvas.
fn sheet_with_two_viewports() -> Scene {
    let mut scene = model_of_lines();
    scene
        .session
        .document
        .add_layout("Sheet")
        .expect("unique layout");
    scene.set_current_layout("Sheet".to_string());
    for x in [-30.0, 30.0] {
        let mut viewport = Viewport::new();
        viewport.center = Vector3::new(x, 0.0, 0.0);
        viewport.width = 40.0;
        viewport.height = 40.0;
        viewport.view_target = Vector3::new(5.0, 1.5, 0.0);
        viewport.view_height = 12.0;
        scene.add_entity(EntityType::Viewport(Box::new(viewport)));
    }
    scene.view_state.camera.borrow_mut().fit_to_bounds(
        glam::Vec3::new(-60.0, -30.0, 0.0),
        glam::Vec3::new(60.0, 30.0, 0.0),
        CANVAS.width / CANVAS.height,
    );
    rest(&scene);
    scene
}

#[test]
fn the_sheets_viewports_keep_their_frames_when_navigation_starts_and_stops() {
    let mut scene = sheet_with_two_viewports();
    let _ = signatures(&scene);
    let still = signatures(&scene);
    assert!(still.len() >= 3, "the sheet and its two viewports");
    // Something else navigates (a pan in another view): nothing here moves.
    moving(&mut scene);
    assert_eq!(
        still,
        signatures(&scene),
        "the sheet's viewports are drawn again when navigation starts"
    );
    rest(&scene);
    assert_eq!(
        still,
        signatures(&scene),
        "the sheet's viewports are drawn again when navigation stops"
    );
}

/// The guard on the other side: a view that draws point clouds draws a
/// share of their points while the scene navigates and all of them once it
/// rests, so its signature tells the two apart.
#[test]
fn a_view_with_point_clouds_draws_them_whole_again_once_it_rests() {
    let mut scene = model_of_lines();
    let _ = signatures(&scene);
    let clouds = Arc::new(PointCloudSet {
        point_size: 2.0,
        clouds: vec![Arc::new(PlacedCloud {
            key: 7,
            instances: vec![PointInstance {
                pos: [1.0, 1.0, 0.0],
                pos_low: [0.0; 3],
                color: [255, 0, 0, 255],
                normal: [0; 4],
            }],
            details: Vec::new(),
        })],
        entities: Vec::new(),
    });
    let with_clouds = |scene: &Scene| {
        let mut primitive = frame(scene);
        primitive.viewports[0].point_clouds = Arc::clone(&clouds);
        let share = primitive.viewports[0].point_cloud_light[2];
        (share, primitive.frame_signatures(CANVAS))
    };
    moving(&mut scene);
    let (moving_share, moving_frame) = with_clouds(&scene);
    rest(&scene);
    let (resting_share, resting_frame) = with_clouds(&scene);
    assert!(moving_share < 1.0, "a share of the points while moving");
    assert_eq!(resting_share, 1.0, "every point at rest");
    assert_ne!(
        moving_frame, resting_frame,
        "the view is drawn again at rest with every point of its clouds"
    );
}

// ── A kept frame still takes the outline of the step the view rests at ──

/// A reference to a block holding a cylinder, selected, fitted to a view of
/// 800 x 600 px and at rest.
fn selected_cylinder() -> Scene {
    use document::entities::{AcisData, Insert, Solid3D};
    let body =
        crate::scene::model::solid_model::cylinder_solid([0.0; 3], 1.0, 3.0).expect("cylinder");
    let sat = crate::scene::convert::acis_export::solid_to_sat(&body).expect("sat");
    let mut solid = Solid3D::new();
    solid.acis_data = AcisData::from_sat(&sat.to_sat_string());
    let mut scene = Scene::new();
    scene.define_block_raw("PART", Vector3::ZERO, vec![EntityType::Solid3D(Box::new(solid))]);
    let reference = scene.add_entity(EntityType::Insert(Box::new(Insert::new("PART", Vector3::ZERO))));
    scene.populate_meshes_from_document();
    scene.selection.borrow_mut().view.vp_size = (VIEW.width, VIEW.height);
    scene.fit_all();
    scene.select_entities(&[reference]);
    rest(&scene);
    scene
}

const VIEW: iced::Rectangle = iced::Rectangle {
    x: 0.0,
    y: 0.0,
    width: 800.0,
    height: 600.0,
};

/// Sets the view so that one unit of the drawing covers `pixels`.
fn show_at(scene: &Scene, pixels: f32) {
    let mut camera = scene.view_state.camera.borrow_mut();
    let half_height = VIEW.height * 0.5 / pixels;
    camera.distance = half_height / (camera.fov_y * 0.5).tan();
}

/// A device and the viewport slots the canvas keeps on it. GPU errors are
/// counted process-wide: run alone,
/// `cargo test -p ocs_render --lib settle_frame -- --ignored --test-threads=1`.
struct Gpu {
    device: iced::wgpu::Device,
    queue: iced::wgpu::Queue,
    pipeline: crate::scene::pipeline::MultiPipeline,
}

impl Gpu {
    fn new() -> Self {
        use iced::futures::executor::block_on;
        use iced::wgpu;
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .expect("GPU adapter");
        let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: adapter.limits(),
            ..Default::default()
        }))
        .expect("GPU device");
        let mut pipeline = crate::scene::pipeline::MultiPipeline::new_headless(
            &device,
            &queue,
            wgpu::TextureFormat::Bgra8UnormSrgb,
        );
        pipeline.gpu_error_epoch = crate::scene::pipeline::gpu_errors_seen();
        Self {
            device,
            queue,
            pipeline,
        }
    }

    /// Build and prepare one frame with the selection shown, as the canvas
    /// does, and count it as drawn.
    fn frame(&mut self, scene: &Scene) -> super::Primitive {
        let primitive = scene.build_viewports(
            VIEW,
            ViewportRenderMode::Wireframe2D,
            None,
            false,
            true,
            [1.0; 4],
        );
        primitive.prepare_inner(
            &mut self.pipeline,
            &self.device,
            &self.queue,
            &VIEW,
            iced::Size::new(VIEW.width as u32, VIEW.height as u32),
            1.0,
            false,
        );
        self.pipeline
            .frame_rendered
            .store(true, std::sync::atomic::Ordering::Relaxed);
        self.queue.submit([]);
        primitive
    }
}

#[test]
#[ignore = "requires a GPU adapter"]
fn a_kept_frame_takes_the_outline_of_the_step_the_view_rests_at() {
    let mut gpu = Gpu::new();
    let mut scene = selected_cylinder();
    show_at(&scene, 1.0);
    let _ = gpu.frame(&scene);
    let _ = gpu.frame(&scene);
    // A wheel zoom: the outline keeps its step while the view moves.
    moving(&mut scene);
    show_at(&scene, 30.0);
    let zoomed = gpu.frame(&scene);
    // At rest the outline is built for the new step; the frame is the one
    // the zoom ended on.
    rest(&scene);
    let rested = gpu.frame(&scene);
    let outline = &rested.viewports[0].selected_annotation_context_wires;
    assert!(
        !Arc::ptr_eq(
            outline,
            &zoomed.viewports[0].selected_annotation_context_wires
        ),
        "the outline of the new step"
    );
    let slot = gpu.pipeline.slot_by_instance[&rested.viewports[0].instance_id];
    let shown = &gpu.pipeline.inners[slot];
    assert!(
        shown.skip_geometry,
        "the frame the zoom ended on is drawn again once the view rests"
    );
    assert!(
        shown
            .cached_selected_annotation_source
            .as_ref()
            .is_some_and(|uploaded| Arc::ptr_eq(uploaded, outline)),
        "the kept frame shows the outline of the step before"
    );
}

// ── The fraction of a pixel a frame is drawn at ──

#[test]
fn a_frame_slid_by_a_fraction_of_a_pixel_is_kept_only_while_the_view_moves() {
    use super::holds_frame;
    let (sig, origin) = (7, [0, 0]);
    let slid = [0.25f32.to_bits(), 0];
    assert!(holds_frame(sig, origin, sig, origin, false));
    assert!(holds_frame(sig, origin, sig, slid, true));
    assert!(!holds_frame(sig, origin, sig, slid, false));
    assert!(!holds_frame(sig, origin, 8, origin, true));
    assert!(!holds_frame(u64::MAX, origin, u64::MAX, origin, false));
}

/// The design of the whole-pixel sheet pan holds: a pan of the sheet that
/// slides its viewports by a fraction of a pixel keeps their frames while
/// the scene navigates, and draws them on their exact spot once it rests.
#[test]
fn a_sheet_slid_by_a_fraction_of_a_pixel_draws_its_viewports_again_at_rest() {
    // 8 px a unit, exactly: 1024 px over 128 units of paper.
    const SHEET: iced::Rectangle = iced::Rectangle {
        x: 0.0,
        y: 0.0,
        width: 1024.0,
        height: 512.0,
    };
    let mut scene = sheet_with_two_viewports();
    let fit = |scene: &Scene, x: f32| {
        scene.view_state.camera.borrow_mut().fit_to_bounds(
            glam::Vec3::new(-64.0 + x, -32.0, 0.0),
            glam::Vec3::new(64.0 + x, 32.0, 0.0),
            2.0,
        );
    };
    // A quarter of a pixel off the pixel grid, so that a slide by another
    // quarter keeps every edge between the same two pixels.
    fit(&scene, -1.0 / 32.0);
    rest(&scene);
    let frame_at = |scene: &Scene| {
        let primitive = scene.build_viewports(
            SHEET,
            ViewportRenderMode::Wireframe2D,
            None,
            false,
            false,
            [1.0; 4],
        );
        (
            primitive.frame_signatures(SHEET),
            primitive.frame_origins(SHEET),
            primitive.frame_navigating(),
        )
    };
    let _ = frame_at(&scene);
    let (first_sigs, first_origins, _) = frame_at(&scene);
    assert!(first_sigs.len() >= 3, "the sheet and its two viewports");
    // Each slot's record, kept as `prepare_inner` keeps it (`settle_slot`),
    // with the navigation flag each viewport is told.
    let mut slots: Vec<(u64, [u32; 2])> = first_sigs.into_iter().zip(first_origins).collect();
    // Each step: whether every viewport (not the sheet, index 0) keeps its
    // frame.
    let mut step = |scene: &Scene| -> Vec<bool> {
        let (sigs, origins, navigating) = frame_at(scene);
        (0..sigs.len())
            .map(|v| {
                let (sig, origin) = &mut slots[v];
                super::settle_slot(sig, origin, sigs[v], origins[v], navigating[v])
            })
            .skip(1)
            .collect()
    };
    moving(&mut scene);
    assert!(
        step(&scene).iter().all(|&kept| kept),
        "navigation starting draws the viewports again"
    );
    // The sheet pans by a quarter of a pixel.
    fit(&scene, -2.0 / 32.0);
    assert!(
        step(&scene).iter().all(|&kept| kept),
        "a slide by a fraction of a pixel draws the viewports while moving"
    );
    rest(&scene);
    assert!(
        step(&scene).iter().all(|&kept| !kept),
        "at rest the viewports are drawn on their exact spot"
    );
    assert!(
        step(&scene).iter().all(|&kept| kept),
        "and kept after that"
    );
}

/// A frame kept for its signature must still take the outline around the
/// selection built again since its slot uploaded one, and only then.
#[test]
fn a_kept_frame_takes_an_outline_built_again_since_its_upload() {
    use std::sync::Arc;
    let outline = Arc::new(vec![super::WireModel::default()]);
    let none = Arc::new(Vec::new());
    let uploaded = Some(Arc::clone(&outline));
    let nothing: Option<Arc<Vec<super::WireModel>>> = None;
    // The same outline: nothing to take.
    assert_eq!(
        super::outlines_changed([&uploaded, &nothing], [&outline, &none]),
        (false, false)
    );
    // Built again for the step the view rests at: a new Arc.
    let rebuilt = Arc::new(vec![super::WireModel::default()]);
    assert_eq!(
        super::outlines_changed([&uploaded, &nothing], [&rebuilt, &none]),
        (true, false)
    );
    // A hover outline appearing where the slot had none.
    assert_eq!(
        super::outlines_changed([&uploaded, &nothing], [&outline, &rebuilt]),
        (false, true)
    );
    // Empty both times, whatever the Arc: nothing to take.
    let empty_again = Arc::new(Vec::new());
    let uploaded_empty = Some(Arc::clone(&none));
    assert_eq!(
        super::outlines_changed([&uploaded_empty, &nothing], [&empty_again, &none]),
        (false, false)
    );
}
