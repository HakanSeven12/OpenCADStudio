//! Sheets that show the same model draw it from the same walks: a switch to
//! another sheet does not walk the model's block references again for fills
//! the sheet it leaves already found.

use document::entities::{BoundaryEdge, BoundaryPath, Hatch, Insert, PolylineEdge, Viewport};
use document::types::{Vector2, Vector3};
use document::{EntityType, Handle};

use crate::scene::base_walk_tests::{add_layer, frame};
use crate::scene::Scene;

fn square(x: f64) -> EntityType {
    let mut hatch = Hatch::new();
    hatch.is_solid = true;
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        [[x, 0.0], [x + 1.0, 0.0], [x + 1.0, 1.0], [x, 1.0]]
            .into_iter()
            .map(|p| Vector2::new(p[0], p[1]))
            .collect(),
        true,
    )));
    hatch.paths.push(path);
    EntityType::Hatch(Box::new(hatch))
}

/// Three references to a block holding a fill, and two sheets, each with one
/// viewport on them that freezes nothing.
fn two_sheets() -> (Scene, Vec<Handle>) {
    let mut scene = Scene::new();
    add_layer(&mut scene, "TREES");
    scene.define_block_raw("TREE", Vector3::ZERO, vec![square(0.0)]);
    let trees = (0..3)
        .map(|index| {
            let mut insert = Insert::new("TREE", Vector3::new(10.0 * f64::from(index), 0.0, 0.0));
            insert.common.layer = "TREES".to_string();
            scene.add_entity(EntityType::Insert(insert))
        })
        .collect();
    for name in ["A", "B"] {
        scene.session.document.add_layout(name).expect("unique layout");
        scene.set_current_layout(name.to_string());
        let mut viewport = Viewport::new();
        viewport.center = Vector3::new(50.0, 0.0, 0.0);
        viewport.width = 60.0;
        viewport.height = 30.0;
        viewport.view_target = Vector3::new(10.0, 0.0, 0.0);
        viewport.view_height = 30.0;
        viewport.custom_scale = 1.0;
        scene.add_entity(EntityType::Viewport(Box::new(viewport)));
    }
    (scene, trees)
}

/// The walks the fill memo holds that found the references' fills.
fn walks_holding(scene: &Scene, trees: &[Handle]) -> usize {
    scene
        .memos
        .instanced_fills
        .borrow()
        .values()
        .filter(|walk| walk.fills.iter().any(|(host, _)| trees.contains(host)))
        .count()
}

#[test]
fn a_second_sheet_draws_the_model_fills_the_first_one_walked() {
    let (mut scene, trees) = two_sheets();
    scene.set_current_layout("A".to_string());
    let _ = frame(&scene);
    assert_eq!(walks_holding(&scene, &trees), 1, "sheet A walks the model's fills");
    scene.set_current_layout("B".to_string());
    let _ = frame(&scene);
    assert_eq!(
        walks_holding(&scene, &trees),
        1,
        "sheet B draws the same model, with nothing frozen: it reuses that walk"
    );
}
