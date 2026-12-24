//! The model-space area of each layout viewport, shown in the Model tab.

use super::*;
use document::entities::{LwPolyline, LwVertex, Viewport};
use document::types::{Vector2, Vector3};
use glam::DVec2;

/// A 200 x 100 viewport at (100, 100) on the sheet, at 1:50, that shows the
/// model from (0, 0) to (10000, 5000).
fn sheet_viewport() -> Viewport {
    let mut viewport = Viewport::new();
    viewport.center = Vector3::new(100.0, 100.0, 0.0);
    viewport.width = 200.0;
    viewport.height = 100.0;
    viewport.view_target = Vector3::new(5000.0, 2500.0, 0.0);
    viewport.view_height = 5000.0;
    viewport
}

fn add_viewport(scene: &mut Scene, layout: &str, viewport: Viewport) -> Handle {
    let handle = scene
        .session
        .document
        .add_entity_to_layout(EntityType::Viewport(Box::new(viewport)), layout)
        .expect("the layout takes the viewport");
    scene.bump_entities(&[(handle, ChangeKind::Added)]);
    handle
}

/// A scene with the layout `A-101` and one viewport on it.
fn scene_with_one_area() -> (Scene, Handle) {
    let mut scene = Scene::new();
    scene.add_layout("A-101").expect("the layout is made");
    let viewport = add_viewport(&mut scene, "A-101", sheet_viewport());
    (scene, viewport)
}

fn assert_ring(got: &[DVec2], want: &[DVec2]) {
    assert_eq!(got.len(), want.len(), "outline {got:?}, expected {want:?}");
    for (g, w) in got.iter().zip(want) {
        assert!(
            (*g - *w).length() < 1e-6,
            "outline {got:?}, expected {want:?}"
        );
    }
}

#[test]
fn a_viewport_area_is_its_sheet_rectangle_in_model_space() {
    let (scene, viewport) = scene_with_one_area();
    let areas = scene.viewport_areas();
    assert_eq!(areas.len(), 1, "one viewport, one area");
    let area = &areas[0];
    assert_eq!(area.layout, "A-101");
    assert_eq!(area.viewport, viewport);
    assert_eq!(area.label, "A-101  1:50");
    assert_ring(
        &area.outline,
        &[
            DVec2::new(0.0, 0.0),
            DVec2::new(10000.0, 0.0),
            DVec2::new(10000.0, 5000.0),
            DVec2::new(0.0, 5000.0),
        ],
    );
}

#[test]
fn a_twisted_viewport_area_turns_with_the_twist() {
    let mut scene = Scene::new();
    scene.add_layout("A-101").unwrap();
    let mut viewport = sheet_viewport();
    viewport.twist_angle = std::f64::consts::FRAC_PI_2;
    let handle = add_viewport(&mut scene, "A-101", viewport);
    let frame = scene
        .viewport_frame(handle)
        .expect("a plan view has a frame");
    let to_model = frame.paper_to_model_matrix();
    let want: Vec<DVec2> = [(0.0, 50.0), (200.0, 50.0), (200.0, 150.0), (0.0, 150.0)]
        .into_iter()
        .map(|(x, y)| to_model.transform_point2(DVec2::new(x, y)))
        .collect();
    let areas = scene.viewport_areas();
    assert_ring(&areas[0].outline, &want);
    // The twist turns the area: its first edge is no longer along model X.
    let edge = areas[0].outline[1] - areas[0].outline[0];
    assert!(
        edge.x.abs() < 1e-6,
        "a quarter turn makes the first edge vertical: {edge:?}"
    );
}

#[test]
fn a_clipped_viewport_area_follows_its_clip_boundary() {
    let mut scene = Scene::new();
    scene.add_layout("A-101").unwrap();
    let mut triangle = LwPolyline::new();
    triangle.vertices = vec![
        LwVertex::new(Vector2::new(0.0, 50.0)),
        LwVertex::new(Vector2::new(200.0, 50.0)),
        LwVertex::new(Vector2::new(100.0, 150.0)),
    ];
    triangle.is_closed = true;
    let boundary = scene
        .session
        .document
        .add_entity_to_layout(EntityType::LwPolyline(triangle), "A-101")
        .unwrap();
    let mut viewport = sheet_viewport();
    viewport.clip_boundary_handle = boundary;
    viewport.status.non_rectangular_clipping = true;
    add_viewport(&mut scene, "A-101", viewport);
    assert_ring(
        &scene.viewport_areas()[0].outline,
        &[
            DVec2::new(0.0, 0.0),
            DVec2::new(10000.0, 0.0),
            DVec2::new(5000.0, 5000.0),
        ],
    );
}

#[test]
fn viewport_areas_leave_out_sheet_off_and_non_plan_viewports() {
    let mut scene = Scene::new();
    scene.add_layout("A-101").unwrap();
    let mut off = sheet_viewport();
    off.status.is_on = false;
    add_viewport(&mut scene, "A-101", off);
    let mut elevation = sheet_viewport();
    elevation.view_direction = Vector3::new(1.0, 0.0, 0.0);
    add_viewport(&mut scene, "A-101", elevation);
    assert!(
        scene.viewport_areas().is_empty(),
        "the sheet, an off viewport and an elevation show no area: {:?}",
        scene
            .viewport_areas()
            .iter()
            .map(|a| a.viewport)
            .collect::<Vec<_>>()
    );
}

#[test]
fn viewport_areas_follow_layout_and_viewport_changes() {
    let (mut scene, viewport) = scene_with_one_area();
    assert_eq!(scene.viewport_areas().len(), 1);
    scene.add_layout("A-102").unwrap();
    add_viewport(&mut scene, "A-102", sheet_viewport());
    let layouts: Vec<String> = scene
        .viewport_areas()
        .iter()
        .map(|a| a.layout.clone())
        .collect();
    assert_eq!(layouts, ["A-101", "A-102"]);

    let Some(EntityType::Viewport(vp)) = scene.session.document.get_entity_mut(viewport) else {
        panic!("the viewport is there");
    };
    vp.view_target = Vector3::new(6000.0, 2500.0, 0.0);
    scene.bump_entities(&[(viewport, ChangeKind::Modified)]);
    let first = scene.viewport_areas()[0].outline[0];
    assert!(
        (first - DVec2::new(1000.0, 0.0)).length() < 1e-6,
        "the area moved with the view: {first:?}"
    );
}

#[test]
fn viewport_area_at_finds_the_layout_of_the_nearest_outline() {
    let (scene, _) = scene_with_one_area();
    assert_eq!(
        scene
            .viewport_area_at(DVec2::new(5000.0, 1.0), 5.0)
            .as_deref(),
        Some("A-101"),
        "a point near the bottom edge"
    );
    assert_eq!(
        scene.viewport_area_at(DVec2::new(5000.0, 2500.0), 5.0),
        None,
        "the middle of the area is not on its outline"
    );
}

#[test]
fn scale_text_reads_as_a_ratio() {
    use super::viewport_areas::scale_text;
    assert_eq!(scale_text(0.02), "1:50");
    assert_eq!(scale_text(1.0), "1:1");
    assert_eq!(scale_text(2.0), "2:1");
    assert_eq!(scale_text(0.03), "1:33.33");
}

#[test]
fn viewport_area_wires_draw_only_when_switched_on() {
    let (mut scene, _) = scene_with_one_area();
    assert!(
        scene.viewport_area_wires().is_empty(),
        "VPAREAS is off by default"
    );
    scene.display_settings.viewport_areas = true;
    let wires = scene.viewport_area_wires();
    assert_eq!(wires.len(), 1, "one area, one wire");
    assert_eq!(wires[0].points.len(), 5, "a closed ring of four corners");
    assert!(
        !wires[0].text_verts.is_empty(),
        "the wire carries its label"
    );
}

#[test]
fn viewport_area_wires_do_not_plot_or_snap() {
    let (mut scene, _) = scene_with_one_area();
    scene.display_settings.viewport_areas = true;
    let wires = scene.viewport_area_wires();
    assert!(
        wires.iter().all(|w| !w.plot_visible),
        "the outlines never plot"
    );
    let names: Vec<String> = wires.iter().map(|w| w.name.as_str().to_string()).collect();
    assert!(
        scene
            .hit_test_wires()
            .wires
            .iter()
            .all(|w| !names.iter().any(|n| n == w.name.as_str())),
        "the outlines are not in the wires that clicks and snaps test"
    );
}

#[test]
fn viewport_areas_follow_a_renamed_or_deleted_layout() {
    let (mut scene, _) = scene_with_one_area();
    scene.add_layout("A-102").unwrap();
    add_viewport(&mut scene, "A-102", sheet_viewport());
    assert_eq!(scene.viewport_areas().len(), 2);
    // A rename changes the layouts alone, not the geometry.
    scene.rename_layout("A-101", "B-201");
    let areas = scene.viewport_areas();
    assert_eq!(areas[0].layout, "B-201");
    assert_eq!(areas[0].label, "B-201  1:50");
    assert!(scene.delete_layout("A-102"));
    let layouts: Vec<String> = scene
        .viewport_areas()
        .iter()
        .map(|a| a.layout.clone())
        .collect();
    assert_eq!(layouts, ["B-201"], "a deleted layout's areas go with it");
}

#[test]
fn viewport_areas_follow_a_rescaled_or_switched_off_viewport() {
    let (mut scene, viewport) = scene_with_one_area();
    assert_eq!(scene.viewport_areas()[0].label, "A-101  1:50");
    let Some(EntityType::Viewport(vp)) = scene.session.document.get_entity_mut(viewport) else {
        panic!("the viewport is there");
    };
    vp.view_height = 2500.0;
    scene.bump_entities(&[(viewport, ChangeKind::Modified)]);
    assert_eq!(scene.viewport_areas()[0].label, "A-101  1:25");
    let Some(EntityType::Viewport(vp)) = scene.session.document.get_entity_mut(viewport) else {
        panic!("the viewport is there");
    };
    vp.status.is_off = true;
    scene.bump_entities(&[(viewport, ChangeKind::Modified)]);
    assert!(
        scene.viewport_areas().is_empty(),
        "a viewport turned off has no area"
    );
}

/// A viewport with no saved view shows the model fitted in it, and its
/// area is where it shows it: the same mapping as `viewport_frame`.
#[test]
fn an_auto_fit_viewport_area_is_where_the_layout_shows_the_model() {
    let mut scene = Scene::new();
    scene.add_entity(EntityType::Line(document::entities::Line::from_points(
        Vector3::new(100_000.0, 50_000.0, 0.0),
        Vector3::new(100_400.0, 50_200.0, 0.0),
    )));
    scene.add_layout("A-101").unwrap();
    let mut viewport = sheet_viewport();
    viewport.view_target = Vector3::ZERO;
    viewport.view_center = Vector3::new(30.0, 40.0, 0.0);
    let handle = add_viewport(&mut scene, "A-101", viewport);
    let frame = scene
        .viewport_frame(handle)
        .expect("a plan view has a frame");
    let to_model = frame.paper_to_model_matrix();
    let want: Vec<DVec2> = [(0.0, 50.0), (200.0, 50.0), (200.0, 150.0), (0.0, 150.0)]
        .into_iter()
        .map(|(x, y)| to_model.transform_point2(DVec2::new(x, y)))
        .collect();
    let area = &scene.viewport_areas()[0];
    assert_ring(&area.outline, &want);
    let middle = (area.outline[0] + area.outline[2]) * 0.5;
    assert!(
        (middle - DVec2::new(100_200.0, 50_100.0)).length() < 1.0,
        "the area is round the model, not at the origin: {middle:?}"
    );
}

/// The `sheet_viewport` area moved to (10000, 10000) .. (20000, 15000), so
/// no corner is at the origin.
fn scene_with_an_area_off_the_origin() -> Scene {
    let mut scene = Scene::new();
    scene.add_layout("A-101").unwrap();
    let mut viewport = sheet_viewport();
    viewport.view_target = Vector3::new(15000.0, 12500.0, 0.0);
    add_viewport(&mut scene, "A-101", viewport);
    scene
}

#[test]
fn the_label_is_a_twentieth_of_the_area_high_at_its_top_left_corner() {
    let scene = scene_with_an_area_off_the_origin();
    let area = &scene.viewport_areas()[0];
    assert!(
        (area.label_height - 250.0).abs() < 1e-6,
        "{}",
        area.label_height
    );
    assert!(
        (area.label_at - DVec2::new(10125.0, 14875.0)).length() < 1e-6,
        "{:?}",
        area.label_at
    );
}

#[test]
fn viewport_area_at_reads_each_edge_and_the_label() {
    let scene = scene_with_an_area_off_the_origin();
    let at = |x: f64, y: f64| scene.viewport_area_at(DVec2::new(x, y), 5.0);
    assert_eq!(
        at(15000.0, 10001.0).as_deref(),
        Some("A-101"),
        "the bottom edge"
    );
    assert_eq!(
        at(20001.0, 12500.0).as_deref(),
        Some("A-101"),
        "the right edge"
    );
    assert_eq!(
        at(23000.0, 10000.0),
        None,
        "on the bottom edge's line, past its end"
    );
    // The label `A-101  1:50` starts at (10125, 14875), 250 high: 300 from
    // the top edge and 875 from the left one.
    assert_eq!(
        at(11000.0, 14700.0).as_deref(),
        Some("A-101"),
        "inside the label"
    );
    assert_eq!(at(12400.0, 14700.0), None, "right of the label");
    // Its box is 1.2 heights deep, so down to 14575.
    assert_eq!(
        at(11000.0, 14600.0).as_deref(),
        Some("A-101"),
        "inside the label, at its foot"
    );
    assert_eq!(at(11000.0, 14400.0), None, "below the label");
    assert_eq!(
        at(10050.0, 14700.0),
        None,
        "between the left edge and the label"
    );
    assert_eq!(at(15000.0, 12500.0), None, "the middle of the area");
}

#[test]
fn a_clip_boundary_that_repeats_its_first_point_has_no_extra_corner() {
    let mut scene = Scene::new();
    scene.add_layout("A-101").unwrap();
    let mut triangle = LwPolyline::new();
    triangle.vertices = [(0.0, 50.0), (200.0, 50.0), (100.0, 150.0), (0.0, 50.0)]
        .into_iter()
        .map(|(x, y)| LwVertex::new(Vector2::new(x, y)))
        .collect();
    triangle.is_closed = true;
    let boundary = scene
        .session
        .document
        .add_entity_to_layout(EntityType::LwPolyline(triangle), "A-101")
        .unwrap();
    let mut viewport = sheet_viewport();
    viewport.clip_boundary_handle = boundary;
    viewport.status.non_rectangular_clipping = true;
    add_viewport(&mut scene, "A-101", viewport);
    assert_eq!(scene.viewport_areas()[0].outline.len(), 3);
}

/// A layout whose block list names an entity that is gone is not trusted:
/// its viewports come from a scan of the drawing, each once.
#[test]
fn a_damaged_layout_list_is_read_from_the_drawing() {
    for keep_in_list in [false, true] {
        let (mut scene, viewport) = scene_with_one_area();
        let block = scene.layout_block_handle("A-101");
        let record = scene
            .session
            .document
            .block_records
            .iter_mut()
            .find(|record| record.handle == block)
            .expect("the layout block");
        if !keep_in_list {
            record.entity_handles.retain(|h| *h != viewport);
        }
        record.entity_handles.push(Handle::new(0x00FF_FFFF));
        scene.bump_layout_epoch();
        let found: Vec<Handle> = scene.viewport_areas().iter().map(|a| a.viewport).collect();
        assert_eq!(found, [viewport], "kept in the list: {keep_in_list}");
    }
}

#[test]
fn viewport_area_wires_follow_a_moved_viewport() {
    let (mut scene, viewport) = scene_with_one_area();
    scene.display_settings.viewport_areas = true;
    let first = scene.viewport_area_wires()[0].points.clone();
    let Some(EntityType::Viewport(vp)) = scene.session.document.get_entity_mut(viewport) else {
        panic!("the viewport is there");
    };
    vp.view_target = Vector3::new(6000.0, 2500.0, 0.0);
    scene.bump_entities(&[(viewport, ChangeKind::Modified)]);
    assert_ne!(
        scene.viewport_area_wires()[0].points,
        first,
        "the wire moved with the area"
    );
}
