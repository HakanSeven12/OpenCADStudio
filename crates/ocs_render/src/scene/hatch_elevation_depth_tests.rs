//! A fill far off Z = 0, such as a solid hatch at elevation -356, draws only
//! if the view's depth reaches it. That depth is sized from the drawing's
//! extents, which counted each fill's outline at Z = 0. A viewport, ZOOM
//! EXTENTS or a sheet's own fit then left the fill out of the view when
//! nothing else of the drawing reached its height.

use super::*;
use document::entities::{BoundaryEdge, BoundaryPath, Hatch, Line, PolylineEdge, Viewport};
use document::types::{Vector2, Vector3};

/// The height of the fill in the model.
const LOW: f64 = -356.0;

/// Clip-space depth of `point` through `camera`: inside the view volume when
/// it lies in `0.0..=1.0`.
fn clip_depth(camera: &view::camera::Camera, point: glam::DVec3) -> f32 {
    let bounds = iced::Rectangle {
        x: 0.0,
        y: 0.0,
        width: 1200.0,
        height: 800.0,
    };
    let relative = (point - camera.eye()).as_vec3();
    let clip = camera.view_proj_rte(bounds) * relative.extend(1.0);
    clip.z / clip.w
}

fn assert_in_depth(camera: &view::camera::Camera, points: &[glam::DVec3], what: &str) {
    for &point in points {
        let depth = clip_depth(camera, point);
        assert!((0.0..=1.0).contains(&depth), "{what}: {point} is clipped at depth {depth}");
    }
}

/// A solid square fill over `x..x + 2, y..y + 2` at elevation `z`.
fn fill_at(x: f64, y: f64, z: f64) -> EntityType {
    let mut hatch = Hatch::new();
    hatch.is_solid = true;
    hatch.elevation = z;
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        [[x, y], [x + 2.0, y], [x + 2.0, y + 2.0], [x, y + 2.0]]
            .into_iter()
            .map(|p| Vector2::new(p[0], p[1]))
            .collect(),
        true,
    )));
    hatch.paths.push(path);
    EntityType::Hatch(Box::new(hatch))
}

/// Lines on Z = 0 and a fill at Z = `LOW` between them: nothing else of the
/// model reaches the fill's height.
fn model() -> Scene {
    let mut scene = Scene::new();
    scene.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(-5.0, -5.0, 0.0),
        Vector3::new(10.0, 10.0, 0.0),
    )));
    scene.add_entity(fill_at(0.0, 0.0, LOW));
    scene
}

#[test]
fn the_model_extents_reach_a_fill_off_the_plane() {
    let scene = model();
    let (min, max) = scene.model_space_extents().expect("the model has extents");
    assert!(
        (f64::from(min.z) - LOW).abs() < 1e-3,
        "the fill at Z = {LOW} counts in the extents: min.z = {}",
        min.z
    );
    assert!(max.z.abs() < 1e-3, "max.z = {}", max.z);
}

#[test]
fn a_viewport_keeps_a_fill_off_the_plane_in_depth() {
    let mut scene = model();
    scene.session.document.add_layout("Sheet").expect("unique layout");
    scene.set_current_layout("Sheet".to_string());
    let mut viewport = Viewport::new();
    viewport.center = Vector3::new(100.0, 100.0, 0.0);
    viewport.width = 120.0;
    viewport.height = 120.0;
    viewport.view_target = Vector3::new(1.0, 1.0, 0.0);
    viewport.view_height = 20.0;
    viewport.custom_scale = 6.0;
    let viewport = scene.add_entity(EntityType::Viewport(Box::new(viewport)));

    let camera = scene.camera_for_viewport(viewport).expect("the viewport has a camera");
    assert_in_depth(
        &camera,
        &[glam::DVec3::new(1.0, 1.0, LOW), glam::DVec3::new(1.0, 1.0, 0.0)],
        "through the viewport",
    );
}

#[test]
fn zoom_extents_keeps_a_fill_off_the_plane_in_depth() {
    let mut scene = model();
    scene.fit_all();
    let camera = scene.view_state.camera.borrow().clone();
    assert_in_depth(
        &camera,
        &[glam::DVec3::new(1.0, 1.0, LOW), glam::DVec3::new(1.0, 1.0, 0.0)],
        "after ZOOM EXTENTS",
    );
}

#[test]
fn a_sheet_keeps_its_own_fill_off_the_plane_in_depth() {
    let mut scene = Scene::new();
    scene.session.document.add_layout("Sheet").expect("unique layout");
    scene.set_current_layout("Sheet".to_string());
    scene.add_entity(EntityType::Line(Line::from_points(
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(420.0, 297.0, 0.0),
    )));
    scene.add_entity(fill_at(300.0, 250.0, -6040.0));
    scene.fit_all();
    let camera = scene.view_state.camera.borrow().clone();
    assert_in_depth(
        &camera,
        &[glam::DVec3::new(301.0, 251.0, -6040.0), glam::DVec3::new(210.0, 150.0, 0.0)],
        "on the sheet after ZOOM EXTENTS",
    );
}
