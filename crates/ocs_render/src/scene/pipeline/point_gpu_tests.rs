//! The point pass draws what the wire pass drew of the same points.

use document::entities::{Point, ViewportRenderMode};
use document::types::{Color, Vector3};
use document::{EntityType, Handle};

use iced::wgpu;

use super::gpu_tests::{draw_offscreen, test_device, OFFSCREEN_SIDE};
use super::MultiPipeline;
use crate::scene::Scene;

/// Points far enough apart to be told from each other; drawn as
/// wires with `wires`, when each has a thickness too small to see.
fn field(wires: bool, origin: glam::DVec3, mode: i16, size: f64) -> (Scene, Vec<Handle>) {
    let mut scene = Scene::new();
    scene.session.document.header.point_display_mode = mode;
    scene.session.document.header.point_display_size = size;
    let handles = (0..25)
        .map(|at| {
            let mut point = Point::new();
            point.location = Vector3::new(
                origin.x + f64::from(at % 5) * 10.0,
                origin.y + f64::from(at / 5) * 10.0,
                f64::from(at % 3),
            );
            point.thickness = if wires { 1e-11 } else { 0.0 };
            point.common.color = Color::from_index(1 + at as i16 % 7);
            if at % 4 == 0 {
                point.common.line_weight = document::types::LineWeight::Value(100);
            }
            scene.add_entity(EntityType::Point(point))
        })
        .collect();
    (scene, handles)
}

fn look(scene: &mut Scene, origin: glam::DVec3, tilted: bool) {
    scene.session.document.header.lineweight_display = true;
    let mut camera = scene.view_state.camera.borrow_mut();
    camera.fit_to_bounds_f64(
        origin - glam::DVec3::new(5.0, 5.0, 0.0),
        origin + glam::DVec3::new(45.0, 45.0, 3.0),
        1.0,
    );
    if tilted {
        camera.orbit(70.0, 50.0, None);
    }
}

/// Compares the points at `origin` with wires at the origin, for some glyphs
/// and views, with `change` made to each scene first. The wires stay near: at
/// survey coordinates the dot, 0.01 units long with single precision ends,
/// lost its length as a wire.
fn frames_match(origin: glam::DVec3, change: impl Fn(&mut Scene, &[Handle])) {
    let (device, queue) = test_device();
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    for mode in [0, 1, 2, 3, 4, 32, 35, 66, 98] {
        for size in [3.0, -7.0, 0.0] {
            for tilted in [false, true] {
                let [rows, wires] = [false, true].map(|wires| {
                    let origin = if wires { glam::DVec3::ZERO } else { origin };
                    let (mut scene, handles) = field(wires, origin, mode, size);
                    look(&mut scene, origin, tilted);
                    change(&mut scene, &handles);
                    assert_eq!(scene.entity_wires_arc().points.is_empty(), wires);
                    let side = OFFSCREEN_SIDE as f32;
                    let frame = scene.build_viewports(
                        iced::Rectangle::with_size(iced::Size::new(side, side)),
                        ViewportRenderMode::Wireframe2D,
                        None,
                        false,
                        false,
                        [1.0; 4],
                    );
                    let mut pipeline = MultiPipeline::new_headless(
                        &device,
                        &queue,
                        wgpu::TextureFormat::Rgba8Unorm,
                    );
                    draw_offscreen(&device, &queue, &mut pipeline, &frame)
                });
                let lit = |pixels: &[u8]| {
                    pixels
                        .chunks(4)
                        .filter(|pixel| **pixel != pixels[..4])
                        .count()
                };
                let apart = rows
                    .iter()
                    .zip(&wires)
                    .map(|(a, b)| a.abs_diff(*b))
                    .max()
                    .unwrap_or(0);
                let what = format!("PDMODE {mode} PDSIZE {size} tilted {tilted}");
                assert_eq!(lit(&wires) > 0, mode != 1, "{what}: the points show");
                assert!(apart <= 1, "{what}: a colour is {apart} levels apart");
            }
        }
    }
    assert!(
        iced::futures::executor::block_on(validation.pop()).is_none(),
        "GPU validation failed"
    );
}

#[test]
#[ignore = "requires a GPU adapter"]
fn points_draw_the_pixels_their_wires_drew() {
    frames_match(glam::DVec3::ZERO, |_, _| {});
}

#[test]
#[ignore = "requires a GPU adapter"]
fn points_far_from_the_origin_draw_the_same_pixels() {
    frames_match(glam::DVec3::new(500_000.0, 4_000_000.0, 0.0), |_, _| {});
}

#[test]
#[ignore = "requires a GPU adapter"]
fn selected_points_draw_the_pixels_their_wires_drew() {
    frames_match(glam::DVec3::ZERO, |scene, handles| {
        for &handle in handles.iter().step_by(2) {
            scene.select_entity(handle, false);
        }
    });
}

/// A sheet of four viewports onto points on two layers: one shows them all,
/// one freezes a layer, one gives that layer a colour of its own and one is at
/// another scale. Points of the sheet lie under and over the viewports.
///
/// No line crosses a point: lines and points are drawn one after the other, as
/// lines and circles are, so the soft edge of a line over a point blends with
/// what lies under both.
fn sheet(wires: bool, size: f64, fence: bool, plot_styles: bool) -> Scene {
    use crate::scene::base_walk_tests::{add_fence_linetype, add_layer};
    use document::entities::{Line, Viewport};

    let mut scene = Scene::new();
    scene.session.document.header.point_display_mode = 35;
    scene.session.document.header.point_display_size = size;
    let point = |x: f64, y: f64, layer: &str| {
        let mut point = Point::new();
        point.location = Vector3::new(x, y, 0.0);
        point.thickness = if wires { 1e-11 } else { 0.0 };
        point.common.layer = layer.into();
        EntityType::Point(point)
    };
    let survey = add_layer(&mut scene, "SURVEY");
    scene
        .session
        .document
        .layers
        .get_mut("SURVEY")
        .unwrap()
        .color = Color::from_index(3);
    for at in 0..36 {
        let layer = if at % 2 == 0 { "SURVEY" } else { "0" };
        scene.add_entity(point(
            f64::from(at % 6) * 6.0,
            f64::from(at / 6) * 6.0,
            layer,
        ));
    }
    if fence {
        // With it the viewports draw the model from one shared base.
        add_fence_linetype(&mut scene);
        let mut line = Line::from_points(
            Vector3::new(0.0, -20.0, 0.0),
            Vector3::new(30.0, -20.0, 0.0),
        );
        line.common.linetype = "FENCE".into();
        scene.add_entity(EntityType::Line(line));
    }
    scene
        .session
        .document
        .add_layout("Sheet")
        .expect("unique layout");
    scene.set_current_layout("Sheet".to_string());
    if plot_styles {
        let mut settings = scene
            .session
            .effective_plot_settings()
            .expect("sheet settings");
        settings.current_style_sheet = crate::catalog::plot_style::MONOCHROME_PLOT_STYLE.into();
        settings.flags.show_plot_styles = true;
        assert!(scene.set_layout_plot_settings("Sheet", &settings));
    }
    for x in [15.0, 35.0, 60.0, 80.0] {
        scene.add_entity(point(x, 40.0, "SURVEY"));
    }
    for (at, view_height) in [40.0, 40.0, 40.0, 90.0].into_iter().enumerate() {
        let mut viewport = Viewport::new();
        viewport.center = Vector3::new(
            25.0 + 45.0 * (at % 2) as f64,
            25.0 + 45.0 * (at / 2) as f64,
            0.0,
        );
        viewport.width = 40.0;
        viewport.height = 40.0;
        viewport.view_target = Vector3::new(15.0, 15.0, 0.0);
        viewport.view_height = view_height;
        if at == 1 {
            viewport.frozen_layers = vec![survey];
        }
        let handle = scene.add_entity(EntityType::Viewport(Box::new(viewport)));
        if at == 2 {
            scene.session.document.set_layer_viewport_override(
                survey,
                document::objects::KnownXRecordKind::LayerViewportColorOverride,
                handle,
                document::objects::XRecordValue::Int32(
                    crate::scene::view::render::pack_layer_override_color(&Color::from_index(1))
                        .unwrap(),
                ),
            );
        }
    }
    for x in [15.0, 35.0, 60.0, 80.0] {
        scene.add_entity(point(x, 55.0, "0"));
    }
    scene.bump_geometry();
    scene.view_state.camera.borrow_mut().fit_to_bounds(
        glam::Vec3::ZERO,
        glam::Vec3::new(95.0, 95.0, 0.0),
        1.0,
    );
    scene
}

#[test]
#[ignore = "requires a GPU adapter"]
fn a_sheet_draws_the_pixels_the_wires_of_its_points_drew() {
    let (device, queue) = test_device();
    let mut seen = Vec::new();
    for size in [2.0, -6.0] {
        for (fence, plot_styles) in [(false, false), (true, false), (true, true)] {
            let [rows, wires] = [false, true].map(|wires| {
                let scene = sheet(wires, size, fence, plot_styles);
                let side = OFFSCREEN_SIDE as f32;
                let frame = scene.build_viewports(
                    iced::Rectangle::with_size(iced::Size::new(side, side)),
                    ViewportRenderMode::Wireframe2D,
                    None,
                    false,
                    false,
                    [1.0; 4],
                );
                let shared = frame
                    .viewports
                    .iter()
                    .filter(|view| view.arena_base.is_some());
                assert_eq!(shared.count(), if fence { 4 } else { 0 });
                let mut pipeline =
                    MultiPipeline::new_headless(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
                draw_offscreen(&device, &queue, &mut pipeline, &frame)
            });
            let apart = rows
                .iter()
                .zip(&wires)
                .filter(|(a, b)| a.abs_diff(**b) > 1)
                .count();
            assert_eq!(
                apart, 0,
                "PDSIZE {size}, shared base {fence}, plot styles {plot_styles}"
            );
            assert!(!seen.contains(&rows), "each of the sheets looks different");
            seen.push(rows);
        }
    }
}
