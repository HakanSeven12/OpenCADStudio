//! A drawing with a 3D face draws its other lines from a copy that leaves the
//! faces out (the face pass draws them). The selection highlight finds an
//! object's lines in that copy through the handle index, so after an object is
//! drawn or edited the index must address the copy, not the model's full set:
//! addressed by the full set, a selected object was found nowhere and showed
//! with no highlight and no halo.

use document::entities::{Face3D, Line, ViewportRenderMode};
use document::types::Vector3;
use document::{EntityType, Handle};

use crate::scene::pipeline::wire_arena::{build_handle_index, patch_handle_index};
use crate::scene::view::render::Primitive;
use crate::scene::Scene;

fn line(y: f64) -> EntityType {
    EntityType::Line(Line::from_points(
        Vector3::new(0.0, y, 0.0),
        Vector3::new(10.0, y, 0.0),
    ))
}

/// A flat 3D face far from the lines, as in a plan that keeps a few faces
/// away from what is being drawn.
fn far_face() -> EntityType {
    EntityType::Face3D(Box::new(Face3D::new(
        Vector3::new(1000.0, 1000.0, 0.0),
        Vector3::new(1010.0, 1000.0, 0.0),
        Vector3::new(1010.0, 1005.0, 0.0),
        Vector3::new(1000.0, 1005.0, 0.0),
    )))
}

fn frame(scene: &Scene) -> Primitive {
    let canvas = iced::Rectangle {
        x: 0.0,
        y: 0.0,
        width: 800.0,
        height: 600.0,
    };
    scene.build_viewports(
        canvas,
        ViewportRenderMode::Wireframe2D,
        None,
        false,
        false,
        [1.0; 4],
    )
}

/// The names of the wires the highlight finds for `drawn`, after the frame
/// that follows drawing it: the renderer keeps the handle index of the set it
/// draws and patches it with the frame's edits, or rebuilds it when the patch
/// says its edits do not address that set (`view::render`, wire prepare).
/// Also returns whether the frame delivered a patch at all.
fn found_after_drawing(with_face: bool) -> (Vec<String>, bool, Handle) {
    let mut scene = Scene::new();
    if with_face {
        scene.add_entity(far_face());
    }
    scene.add_entity(line(0.0));
    let first = frame(&scene);
    let wires = first.viewports[0].wires.upgrade().expect("the first frame's wires");
    let mut index = build_handle_index(&wires);

    let drawn = scene.add_entity(line(5.0));
    let second = frame(&scene);
    let view = &second.viewports[0];
    let wires = view.wires.upgrade().expect("the second frame's wires");
    let patched = view.wire_patch.is_some();
    match view.wire_patch.as_ref() {
        Some((_, patch)) if !patch.rebuild_handle_index => {
            patch_handle_index(&mut index, &patch.index_edits)
        }
        _ => index = build_handle_index(&wires),
    }
    let names = index
        .get(&drawn.value())
        .map(|slots| {
            slots
                .iter()
                .map(|&slot| {
                    wires
                        .get(slot as usize)
                        .map_or_else(|| "<past the end>".to_string(), |wire| wire.name.to_string())
                })
                .collect()
        })
        .unwrap_or_default();
    drop(first);
    (names, patched, drawn)
}

fn assert_found(with_face: bool) {
    let (names, patched, drawn) = found_after_drawing(with_face);
    assert!(patched, "drawing a line patches the wires (face={with_face})");
    let want = drawn.value().to_string();
    assert!(
        !names.is_empty() && names.iter().all(|name| *name == want),
        "the highlight finds the drawn line {want} as {names:?} (face={with_face})"
    );
}

#[test]
fn a_line_drawn_in_a_plain_drawing_is_found_for_its_highlight() {
    assert_found(false);
}

#[test]
fn a_line_drawn_in_a_drawing_with_a_3d_face_is_found_for_its_highlight() {
    assert_found(true);
}

/// The face pass draws a 3D face, so no line of the set the highlight
/// searches carries it: selected, it showed its grips and no highlight.
#[test]
fn a_selected_3d_face_draws_its_edges_in_the_highlight() {
    let mut scene = Scene::new();
    scene.add_entity(line(0.0));
    let mut hidden_edge = Face3D::new(
        Vector3::new(20.0, 0.0, 0.0),
        Vector3::new(30.0, 0.0, 0.0),
        Vector3::new(30.0, 5.0, 0.0),
        Vector3::new(20.0, 5.0, 0.0),
    );
    hidden_edge.invisible_edges.set_third_invisible(true);
    let face = scene.add_entity(EntityType::Face3D(Box::new(hidden_edge)));
    scene.select_entity(face, true);
    let canvas = iced::Rectangle {
        x: 0.0,
        y: 0.0,
        width: 800.0,
        height: 600.0,
    };
    let shown = scene.build_viewports(
        canvas,
        ViewportRenderMode::Wireframe2D,
        None,
        false,
        true,
        [1.0; 4],
    );
    let name = face.value().to_string();
    let edges: Vec<_> = shown.viewports[0]
        .selected_annotation_context_wires
        .iter()
        .filter(|wire| wire.name.to_string() == name)
        .collect();
    assert_eq!(edges.len(), 1, "the selected face's edges are highlighted");
    assert!(edges[0].selected, "drawn as selected");
    // Three visible edges: (20,0)-(30,0)-(30,5), a break, (20,5)-(20,0).
    let points: Vec<[f32; 2]> = edges[0].points.iter().map(|p| [p[0], p[1]]).collect();
    let corners: Vec<_> = points.iter().filter(|p| p[0].is_finite()).copied().collect();
    assert_eq!(corners, [[20.0, 0.0], [30.0, 0.0], [30.0, 5.0], [20.0, 5.0], [20.0, 0.0]]);
    assert_eq!(points.len(), 6, "the hidden edge is a break: {points:?}");
}
