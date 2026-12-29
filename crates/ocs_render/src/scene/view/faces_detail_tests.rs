//! A view that fills faces draws its lines whole. Zoomed out, a view draws the
//! lines with fewer points; a chord of a line that lies on a surface would sink
//! under it, and the surface hides what is under it.

use document::entities::ViewportRenderMode::{self, *};
use document::entities::{Face3D, Insert, Line};
use document::types::Vector3;
use document::EntityType;

use crate::scene::pipeline::face3d_gpu::hold_faces;
use crate::scene::Scene;

fn line() -> EntityType {
    let ends = [0.0, 10.0].map(|x| Vector3::new(x, 0.0, 0.0));
    EntityType::Line(Line::from_points(ends[0], ends[1]))
}

fn face() -> EntityType {
    let corners = [(0.0, 0.0), (10.0, 0.0), (10.0, 5.0), (0.0, 5.0)];
    let [a, b, c, d] = corners.map(|(x, y)| Vector3::new(x, y, 1.0));
    EntityType::Face3D(Box::new(Face3D::new(a, b, c, d)))
}

/// Whether the window may draw the lines of the scene with fewer points.
fn thins(scene: &Scene, mode: ViewportRenderMode) -> bool {
    let canvas = iced::Rectangle {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 500.0,
    };
    let primitive = scene.build_viewports(canvas, mode, None, false, false, [1.0; 4]);
    let view = &primitive.viewports[0];
    let wires = view.wires.upgrade().expect("the wires");
    super::lod_step(view, iced::Size::new(1000, 500), false, || {
        hold_faces(&wires)
    })
    .is_some()
}

#[test]
fn lines_keep_their_points_over_the_faces_of_a_block() {
    let mut lines = Scene::new();
    lines.add_entity(line());
    let mut loose = Scene::new();
    loose.add_entity(line());
    loose.add_entity(face());
    let mut in_a_block = Scene::new();
    in_a_block.add_entity(line());
    in_a_block
        .define_block_from_owned_entities(vec![face()], "ROOF", glam::DVec3::ZERO)
        .expect("the block");
    let roof = Insert::new("ROOF", Vector3::new(0.0, 0.0, 0.0));
    in_a_block.add_entity(EntityType::Insert(Box::new(roof)));
    for mode in [HiddenLine, GouraudShaded] {
        assert!(thins(&lines, mode), "no face hides these lines, {mode:?}");
        assert!(!thins(&loose, mode), "a loose face, {mode:?}");
        assert!(!thins(&in_a_block, mode), "a face in a block, {mode:?}");
    }
    assert!(
        thins(&in_a_block, Wireframe2D),
        "a wireframe fills no faces"
    );
}
